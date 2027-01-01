pub mod f1;

mod api;
mod capture;
mod config;
mod core;
mod identity;
mod live;
mod media;
mod pcstats;
mod recorder;
mod session;
mod store;
mod telemetry;
mod uploader;
mod video;

use std::path::PathBuf;
use std::sync::Arc;

use serde::Serialize;
use tauri::{Manager, State};
use tokio::sync::{Mutex, RwLock};

use crate::capture::{Capture, Frames};
use crate::config::Server;
use crate::core::{Device, Org, Profile, Vehicle};
use crate::live::{Live, LiveStatus};
use crate::media::Media;
use crate::pcstats::PcStats;
use crate::recorder::{Recorder, RecordingStatus};
use crate::session::Session;
use crate::store::{CaptureTarget, Prefs, PrefsFile, Scope, VideoSettings};
use crate::telemetry::{Telemetry, TelemetryStatus};
use crate::uploader::{UploadStatus, Uploader};

type CmdResult<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

struct Pipeline {
    uploader: Option<Arc<Uploader>>,
    telemetry: Option<Telemetry>,
    pc_stats: Option<PcStats>,
    frames: Frames,
    capture: Option<Capture>,
    recorder: Option<Recorder>,
    live: Option<Live>,
}

impl Pipeline {
    fn new() -> Self {
        Self {
            uploader: None,
            telemetry: None,
            pc_stats: None,
            frames: capture::channel(),
            capture: None,
            recorder: None,
            live: None,
        }
    }

    fn recording(&self) -> bool {
        self.recorder
            .as_ref()
            .is_some_and(|r| r.status().borrow().recording)
    }

    fn release_capture_if_idle(&mut self) {
        if !self.recording()
            && self.live.is_none()
            && let Some(c) = self.capture.take()
        {
            c.stop();
        }
    }
}

struct AppState {
    data_dir: PathBuf,
    prefs_file: PrefsFile,
    prefs: Mutex<Prefs>,
    session: RwLock<Arc<Session>>,
    hardware_id: String,
    pipeline: Mutex<Pipeline>,
}

impl AppState {
    async fn session(&self) -> Arc<Session> {
        self.session.read().await.clone()
    }

    async fn update_prefs(&self, f: impl FnOnce(&mut Prefs)) -> CmdResult<Prefs> {
        let mut prefs = self.prefs.lock().await;
        f(&mut prefs);
        self.prefs_file.save(&prefs).map_err(err)?;
        Ok(prefs.clone())
    }

    /// The upload key for the chosen device and vehicle, kept in the OS
    /// credential store.
    async fn upload_key(&self) -> Option<(Server, String)> {
        let prefs = self.prefs.lock().await.clone();
        let (device, vehicle) = (prefs.device_id?, prefs.vehicle_id?);
        let key = store::secret_get(prefs.server, &key_name(&device, &vehicle))
            .ok()
            .flatten()?;
        Some((prefs.server, key))
    }

    async fn media(&self) -> CmdResult<Media> {
        let (server, key) = self
            .upload_key()
            .await
            .ok_or("Set up this PC for a vehicle first.")?;
        Ok(Media::new(api::Client::new(server.api_url()), key))
    }

    /// Which server and vehicle a recording belongs to, so a leftover one is
    /// only ever resumed with that vehicle's key.
    async fn recording_owner(&self) -> Option<String> {
        let prefs = self.prefs.lock().await;
        Some(format!(
            "{}#{}",
            prefs.server.api_url(),
            prefs.vehicle_id.as_deref()?
        ))
    }

    fn recordings_dir(&self) -> PathBuf {
        self.data_dir.join("recordings")
    }
}

fn key_name(device: &str, vehicle: &str) -> String {
    format!("key:{device}:{vehicle}")
}

#[derive(Serialize)]
struct AppInfo {
    version: &'static str,
    server: Server,
    signed_in: bool,
    prefs: Prefs,
    hardware_id: String,
    computer_name: String,
    has_key: bool,
    capture_supported: bool,
}

#[tauri::command]
async fn app_info(state: State<'_, AppState>) -> CmdResult<AppInfo> {
    let prefs = state.prefs.lock().await.clone();
    Ok(AppInfo {
        version: env!("CARGO_PKG_VERSION"),
        server: prefs.server,
        signed_in: state.session().await.signed_in().await,
        hardware_id: state.hardware_id.clone(),
        computer_name: identity::computer_name(),
        has_key: state.upload_key().await.is_some(),
        capture_supported: cfg!(windows),
        prefs,
    })
}

#[tauri::command]
async fn sign_in(
    state: State<'_, AppState>,
    server: Server,
    email: String,
    password: String,
) -> CmdResult<Profile> {
    let session = Arc::new(Session::restore(server));
    session.login(email.trim(), &password).await.map_err(err)?;
    let profile = core::me(&session).await.map_err(err)?;
    let changed = state.prefs.lock().await.server != server;
    if changed {
        stop_everything(&state).await;
        state
            .update_prefs(|p| {
                p.server = server;
                p.org_id = None;
                p.vehicle_id = None;
                p.device_id = None;
                p.scope = None;
            })
            .await?;
    }
    *state.session.write().await = session;
    Ok(profile)
}

#[tauri::command]
async fn sign_out(state: State<'_, AppState>) -> CmdResult<()> {
    state.session().await.logout().await.map_err(err)
}

#[tauri::command]
async fn me(state: State<'_, AppState>) -> CmdResult<Profile> {
    core::me(&*state.session().await).await.map_err(err)
}

#[tauri::command]
async fn list_orgs(state: State<'_, AppState>) -> CmdResult<Vec<Org>> {
    core::orgs(&*state.session().await).await.map_err(err)
}

#[tauri::command]
async fn list_vehicles(state: State<'_, AppState>, org: String) -> CmdResult<Vec<Vehicle>> {
    core::vehicles(&*state.session().await, &org)
        .await
        .map_err(err)
}

#[tauri::command]
async fn can_manage_devices(state: State<'_, AppState>, org: String) -> CmdResult<bool> {
    core::can_manage_devices(&*state.session().await, &org)
        .await
        .map_err(err)
}

/// Registers this PC in the organization (or finds it), connects it to the
/// vehicle and stores the new upload key. Telemetry restarts on the new key.
#[tauri::command]
async fn set_up_device(
    state: State<'_, AppState>,
    org: String,
    vehicle: String,
) -> CmdResult<Device> {
    let session = state.session().await;
    let profile = core::me(&session).await.map_err(err)?;
    let name = core::device_name(&profile, &identity::computer_name());
    let device = core::ensure_device(&session, &org, &state.hardware_id, &name)
        .await
        .map_err(err)?;
    if device.disabled_at.is_some() {
        return Err(
            "This PC's device is disabled in Mapache. Enable it on the Devices page first.".into(),
        );
    }
    let scope = scope_of(&session, &org, &vehicle).await?;
    let connected = core::connect(&session, &org, &vehicle, &device)
        .await
        .map_err(err)?;
    let server = state.prefs.lock().await.server;
    store::secret_set(server, &key_name(&device.id, &vehicle), &connected.api_key).map_err(err)?;

    stop_everything(&state).await;
    state
        .update_prefs(|p| {
            p.org_id = Some(org);
            p.vehicle_id = Some(vehicle);
            p.device_id = Some(device.id.clone());
            p.scope = Some(scope);
        })
        .await?;
    start_telemetry(&state).await?;
    Ok(device)
}

async fn scope_of(session: &Session, org: &str, vehicle: &str) -> CmdResult<Scope> {
    let o = core::orgs(session)
        .await
        .map_err(err)?
        .into_iter()
        .find(|o| o.id == org)
        .ok_or("That organization is no longer available.")?;
    let v = core::vehicles(session, org)
        .await
        .map_err(err)?
        .into_iter()
        .find(|v| v.id == vehicle)
        .ok_or("That vehicle is archived or no longer available.")?;
    Ok(Scope {
        org_name: o.name,
        org_slug: o.slug,
        vehicle_name: v.name,
        vehicle_slug: v.slug,
    })
}

async fn start_telemetry(state: &AppState) -> CmdResult<()> {
    let (server, key) = state
        .upload_key()
        .await
        .ok_or("Set up this PC for a vehicle first.")?;
    let key_id = core::key_id(&key)
        .ok_or("The stored upload key is malformed. Set up the vehicle again.")?
        .to_string();
    let port = state.prefs.lock().await.udp_port;
    let mut pipeline = state.pipeline.lock().await;
    if pipeline.telemetry.is_some() {
        return Ok(());
    }
    let uploader = Arc::new(Uploader::start(server.mqtt(), &key_id, &key));
    let telemetry = Telemetry::start(port, uploader.clone()).await.map_err(|e| {
        format!("Couldn't listen on UDP port {port}: {e}. Close anything else using it, or pick another port.")
    })?;
    pipeline.pc_stats = Some(PcStats::start(uploader.clone()));
    pipeline.uploader = Some(uploader);
    pipeline.telemetry = Some(telemetry);
    Ok(())
}

async fn stop_telemetry(state: &AppState) {
    let (telemetry, pc_stats, uploader) = {
        let mut p = state.pipeline.lock().await;
        (p.telemetry.take(), p.pc_stats.take(), p.uploader.take())
    };
    if let Some(t) = telemetry {
        t.stop();
    }
    if let Some(s) = pc_stats {
        s.stop().await;
    }
    if let Some(u) = uploader.and_then(|u| Arc::try_unwrap(u).ok()) {
        u.stop().await;
    }
}

async fn stop_everything(state: &AppState) {
    stop_telemetry(state).await;
    let mut p = state.pipeline.lock().await;
    if let Some(r) = p.recorder.as_ref() {
        r.stop();
    }
    if let Some(l) = p.live.take() {
        l.stop().await;
    }
    p.release_capture_if_idle();
}

#[tauri::command]
async fn start_streaming(state: State<'_, AppState>) -> CmdResult<()> {
    start_telemetry(&state).await
}

#[tauri::command]
async fn stop_streaming(state: State<'_, AppState>) -> CmdResult<()> {
    stop_telemetry(&state).await;
    Ok(())
}

#[tauri::command]
async fn set_udp_port(state: State<'_, AppState>, port: u16) -> CmdResult<Prefs> {
    if port < 1024 {
        return Err("Pick a port from 1024 to 65535.".into());
    }
    let running = state.pipeline.lock().await.telemetry.is_some();
    stop_telemetry(&state).await;
    let prefs = state.update_prefs(|p| p.udp_port = port).await?;
    if running {
        start_telemetry(&state).await?;
    }
    Ok(prefs)
}

#[tauri::command]
async fn set_capture_target(state: State<'_, AppState>, target: CaptureTarget) -> CmdResult<Prefs> {
    let p = state.pipeline.lock().await;
    if p.capture.is_some() {
        return Err("Stop recording and streaming before changing what's captured.".into());
    }
    drop(p);
    state.update_prefs(|p| p.capture_target = target).await
}

#[tauri::command]
async fn set_video_settings(state: State<'_, AppState>, video: VideoSettings) -> CmdResult<Prefs> {
    video.validate()?;
    if state.pipeline.lock().await.capture.is_some() {
        return Err("Stop recording and streaming before changing video quality.".into());
    }
    state.update_prefs(|p| p.video = video).await
}

async fn ensure_capture(state: &AppState, pipeline: &mut Pipeline) -> CmdResult<()> {
    if pipeline.capture.is_none() {
        let (target, fps) = {
            let prefs = state.prefs.lock().await;
            (prefs.capture_target.clone(), prefs.video.capture_fps())
        };
        pipeline.capture =
            Some(Capture::start(&target, fps, pipeline.frames.clone()).map_err(err)?);
    }
    Ok(())
}

#[tauri::command]
async fn start_recording(state: State<'_, AppState>) -> CmdResult<()> {
    let media = state.media().await?;
    let mut p = state.pipeline.lock().await;
    if p.recording() {
        return Ok(());
    }
    if p.recorder.as_ref().is_some_and(|r| !r.is_done()) {
        return Err("The last recording is still uploading. Try again when it finishes.".into());
    }
    ensure_capture(&state, &mut p).await?;
    let dir = state
        .recordings_dir()
        .join(uuid::Uuid::new_v4().to_string());
    let owner = state.recording_owner().await.unwrap_or_default();
    let video = state.prefs.lock().await.video;
    match Recorder::start(
        &p.frames,
        media,
        owner,
        dir,
        video.record,
        video.record_bitrate(),
    )
    .await
    {
        Ok(r) => {
            p.recorder = Some(r);
            Ok(())
        }
        Err(e) => {
            p.release_capture_if_idle();
            Err(e.to_string())
        }
    }
}

#[tauri::command]
async fn stop_recording(state: State<'_, AppState>) -> CmdResult<()> {
    if let Some(r) = state.pipeline.lock().await.recorder.as_ref() {
        r.stop();
    }
    Ok(())
}

#[tauri::command]
async fn start_live(state: State<'_, AppState>) -> CmdResult<()> {
    let media = state.media().await?;
    let mut p = state.pipeline.lock().await;
    if p.live.is_some() {
        return Ok(());
    }
    ensure_capture(&state, &mut p).await?;
    let video = state.prefs.lock().await.video;
    match Live::start(&p.frames, &media, video.live, video.live_bitrate()).await {
        Ok(l) => {
            p.live = Some(l);
            Ok(())
        }
        Err(e) => {
            p.release_capture_if_idle();
            Err(e.to_string())
        }
    }
}

#[tauri::command]
async fn stop_live(state: State<'_, AppState>) -> CmdResult<()> {
    let mut p = state.pipeline.lock().await;
    if let Some(l) = p.live.take() {
        l.stop().await;
    }
    p.release_capture_if_idle();
    Ok(())
}

#[derive(Serialize)]
struct Status {
    telemetry: Option<TelemetryStatus>,
    upload: Option<UploadStatus>,
    recording: Option<RecordingStatus>,
    live: Option<LiveStatus>,
    capturing: bool,
}

#[tauri::command]
async fn status(state: State<'_, AppState>) -> CmdResult<Status> {
    let mut p = state.pipeline.lock().await;
    if p.live.as_ref().is_some_and(|l| !l.status().borrow().live) {
        let ended = p.live.take();
        if let Some(l) = ended {
            l.stop().await;
        }
        p.release_capture_if_idle();
    }
    if !p.recording() {
        p.release_capture_if_idle();
    }
    Ok(Status {
        telemetry: p.telemetry.as_ref().map(|t| t.status().borrow().clone()),
        upload: p.uploader.as_ref().map(|u| u.status().borrow().clone()),
        recording: p.recorder.as_ref().map(|r| r.status().borrow().clone()),
        live: p.live.as_ref().map(|l| l.status().borrow().clone()),
        capturing: p.capture.is_some(),
    })
}

fn pinned_hardware_id(prefs_file: &PrefsFile, prefs: &mut Prefs) -> String {
    if let Some(id) = prefs.hardware_id.clone() {
        return id;
    }
    let id = identity::hardware_id();
    prefs.hardware_id = Some(id.clone());
    let _ = prefs_file.save(prefs);
    id
}

/// LiveKit's signaling pulls in rustls with `ring` while everything else uses
/// `aws-lc-rs`; with both compiled in, rustls needs the choice made once.
fn install_crypto() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    install_crypto();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let prefs_file = PrefsFile::new(&data_dir);
            let mut prefs = prefs_file.load();
            let hardware_id = pinned_hardware_id(&prefs_file, &mut prefs);
            let session = Arc::new(Session::restore(prefs.server));
            let resume = prefs.device_id.is_some() && prefs.vehicle_id.is_some();
            app.manage(AppState {
                data_dir,
                prefs_file,
                prefs: Mutex::new(prefs),
                session: RwLock::new(session),
                hardware_id,
                pipeline: Mutex::new(Pipeline::new()),
            });
            if resume {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let state = handle.state::<AppState>();
                    if let Err(e) = start_telemetry(&state).await {
                        tracing::warn!("couldn't resume telemetry: {e}");
                    }
                    if let (Ok(media), Some(owner)) =
                        (state.media().await, state.recording_owner().await)
                    {
                        recorder::resume(media, owner, state.recordings_dir()).await;
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            sign_in,
            sign_out,
            me,
            list_orgs,
            list_vehicles,
            can_manage_devices,
            set_up_device,
            start_streaming,
            stop_streaming,
            set_udp_port,
            set_capture_target,
            set_video_settings,
            start_recording,
            stop_recording,
            start_live,
            stop_live,
            status,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
