use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStderr, ChildStdin, Command};
use tokio::sync::{OnceCell, watch};
use tokio::time::{MissedTickBehavior, interval, sleep};

use crate::capture::{Frames, Latest};
use crate::media::{Media, MediaError};
use crate::store::Quality;
use crate::video;

const SEGMENT_SECONDS: u32 = 6;
const KEYFRAME_SECONDS: u32 = 2;
const SCAN_EVERY: Duration = Duration::from_secs(1);
const STDERR_LINES: usize = 20;
#[cfg(windows)]
const ENCODERS: &[&str] = &["h264_nvenc", "h264_qsv", "h264_amf", "h264_mf"];
#[cfg(not(windows))]
const ENCODERS: &[&str] = &["h264_videotoolbox", "libx264"];

#[derive(Debug, Clone, Default, Serialize)]
pub struct RecordingStatus {
    pub recording: bool,
    pub encoder: Option<String>,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate: u64,
    pub stalled: bool,
    pub segments_recorded: u32,
    pub segments_uploaded: u32,
    pub video_id: Option<String>,
    pub finished: bool,
    pub last_error: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum RecorderError {
    #[error("ffmpeg couldn't start: {0}")]
    Ffmpeg(String),
    #[error("no H.264 encoder works on this PC")]
    NoEncoder,
}

/// Records captured frames to fragmented MP4 HLS segments with ffmpeg and
/// uploads each one as soon as ffmpeg closes it, so a recording reaches
/// Mapache while it is still going.
pub struct Recorder {
    status: watch::Receiver<RecordingStatus>,
    stop: watch::Sender<bool>,
    task: tokio::task::JoinHandle<()>,
}

impl Recorder {
    pub async fn start(
        frames: &Frames,
        media: Media,
        dir: PathBuf,
        quality: Quality,
        bitrate: u64,
    ) -> Result<Self, RecorderError> {
        let encoder = encoder().await.ok_or(RecorderError::NoEncoder)?;
        let size = quality.size();
        tokio::fs::create_dir_all(&dir)
            .await
            .map_err(|e| RecorderError::Ffmpeg(e.to_string()))?;
        let child = spawn_ffmpeg(encoder, size, quality.fps, bitrate, &dir)?;

        let (status_tx, status) = watch::channel(RecordingStatus {
            recording: true,
            encoder: Some(encoder.to_string()),
            width: size.0,
            height: size.1,
            fps: quality.fps,
            bitrate,
            ..Default::default()
        });
        let (stop, stop_rx) = watch::channel(false);
        let job = Job {
            media,
            dir,
            size,
            fps: quality.fps,
            started_at_us: chrono::Utc::now().timestamp_micros(),
            status: status_tx,
        };
        let task = tokio::spawn(job.run(child, Latest::new(frames), stop_rx));
        Ok(Self { status, stop, task })
    }

    pub fn status(&self) -> watch::Receiver<RecordingStatus> {
        self.status.clone()
    }

    /// Stops recording. Uploading the remaining segments carries on in the
    /// background; [`Recorder::status`] reports when it is finished.
    pub fn stop(&self) {
        let _ = self.stop.send(true);
    }

    pub fn is_done(&self) -> bool {
        self.task.is_finished()
    }
}

pub fn ffmpeg_path() -> PathBuf {
    let name = if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    };
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|d| d.join(name)))
        .filter(|p| p.exists())
        .unwrap_or_else(|| PathBuf::from(name))
}

fn command() -> Command {
    let mut cmd = Command::new(ffmpeg_path());
    cmd.kill_on_drop(true);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// The first hardware encoder that actually encodes a frame here, falling
/// back to Media Foundation, which every Windows PC has.
async fn encoder() -> Option<&'static str> {
    static PICKED: OnceCell<Option<&'static str>> = OnceCell::const_new();
    *PICKED
        .get_or_init(|| async {
            for &name in ENCODERS {
                let ok = command()
                    .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi"])
                    .args(["-i", "color=c=black:s=256x256:r=30", "-frames:v", "5"])
                    .args(["-pix_fmt", "nv12", "-c:v", name, "-f", "null", "-"])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .await
                    .is_ok_and(|s| s.success());
                if ok {
                    return Some(name);
                }
            }
            None
        })
        .await
}

fn encoder_args(encoder: &str, bitrate: u64) -> Vec<String> {
    let target = bitrate.to_string();
    let peak = (bitrate * 3 / 2).to_string();
    let buffer = (bitrate * 2).to_string();
    let args: Vec<&str> = match encoder {
        "h264_nvenc" => vec![
            "-preset", "p5", "-tune", "hq", "-rc", "vbr", "-b:v", &target, "-maxrate", &peak,
            "-bufsize", &buffer,
        ],
        "h264_qsv" => vec!["-preset", "medium", "-b:v", &target, "-maxrate", &peak],
        "h264_amf" => vec![
            "-quality", "balanced", "-rc", "vbr_peak", "-b:v", &target, "-maxrate", &peak,
        ],
        "h264_mf" => vec!["-b:v", &target, "-rate_control", "pc_vbr"],
        _ => vec!["-b:v", &target, "-maxrate", &peak, "-bufsize", &buffer],
    };
    args.into_iter().map(String::from).collect()
}

/// ffmpeg runs inside the recording's folder with relative paths: its HLS
/// muxer only splits directories on `/`, so a Windows path would put
/// `init.mp4` in whatever folder Wingest was started from.
fn spawn_ffmpeg(
    encoder: &str,
    size: (u32, u32),
    fps: u32,
    bitrate: u64,
    dir: &Path,
) -> Result<Child, RecorderError> {
    let gop = (fps * KEYFRAME_SECONDS).to_string();
    command()
        .current_dir(dir)
        .args(["-hide_banner", "-loglevel", "error", "-f", "rawvideo"])
        .args([
            "-pix_fmt",
            "yuv420p",
            "-video_size",
            &format!("{}x{}", size.0, size.1),
        ])
        .args(["-framerate", &fps.to_string(), "-i", "pipe:0"])
        .args(["-vf", "format=nv12", "-c:v", encoder])
        .args(encoder_args(encoder, bitrate))
        .args(["-g", &gop, "-bf", "0"])
        .args([
            "-force_key_frames",
            &format!("expr:gte(t,n_forced*{KEYFRAME_SECONDS})"),
        ])
        .args(["-f", "hls", "-hls_time", &SEGMENT_SECONDS.to_string()])
        .args(["-hls_list_size", "0", "-hls_segment_type", "fmp4"])
        .args([
            "-hls_fmp4_init_filename",
            "init.mp4",
            "-hls_flags",
            "independent_segments",
        ])
        .args(["-hls_segment_filename", "%08d.m4s", "index.m3u8"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| RecorderError::Ffmpeg(e.to_string()))
}

/// Keeps ffmpeg's last few stderr lines, so a failure can say why.
fn collect_stderr(stderr: ChildStderr) -> Arc<Mutex<VecDeque<String>>> {
    let lines = Arc::new(Mutex::new(VecDeque::new()));
    let sink = lines.clone();
    tokio::spawn(async move {
        let mut reader = BufReader::new(stderr).lines();
        while let Ok(Some(line)) = reader.next_line().await {
            let mut lines = sink.lock().expect("stderr lock");
            if lines.len() == STDERR_LINES {
                lines.pop_front();
            }
            lines.push_back(line);
        }
    });
    lines
}

struct Segment {
    seq: u32,
    duration_us: i64,
    file: String,
}

fn parse_playlist(text: &str) -> Vec<Segment> {
    let mut segments = Vec::new();
    let mut duration: Option<f64> = None;
    for line in text.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            duration = rest.split(',').next().and_then(|d| d.parse().ok());
        } else if !line.is_empty()
            && !line.starts_with('#')
            && let (Some(d), Some(seq)) = (
                duration.take(),
                line.strip_suffix(".m4s").and_then(|s| s.parse().ok()),
            )
        {
            segments.push(Segment {
                seq,
                duration_us: (d * 1_000_000.0) as i64,
                file: line.to_string(),
            });
        }
    }
    segments
}

#[derive(Default)]
struct Progress {
    video: Option<String>,
    init_sent: bool,
    next: u32,
}

struct Job {
    media: Media,
    dir: PathBuf,
    size: (u32, u32),
    fps: u32,
    started_at_us: i64,
    status: watch::Sender<RecordingStatus>,
}

impl Job {
    async fn run(self, mut child: Child, latest: Latest, stop: watch::Receiver<bool>) {
        let stdin = child.stdin.take().expect("stdin is piped");
        let stderr = collect_stderr(child.stderr.take().expect("stderr is piped"));
        let feeder = tokio::spawn(feed(
            stdin,
            latest,
            self.size,
            self.fps,
            stop,
            self.status.clone(),
        ));

        let uploaded = self.upload_while_running(&feeder).await;
        let frames = feeder.await.unwrap_or(0);
        let exit = child.wait().await;
        let ended_at_us = self.started_at_us + frames as i64 * 1_000_000 / i64::from(self.fps);
        let failed = exit.as_ref().map_or(true, |s| !s.success());
        self.status.send_modify(|s| {
            s.recording = false;
            s.stalled = false;
            if failed {
                let why = stderr.lock().expect("stderr lock").back().cloned();
                s.last_error = Some(match why {
                    Some(line) => format!("ffmpeg failed: {line}"),
                    None => "ffmpeg stopped unexpectedly".into(),
                });
            }
        });

        match uploaded {
            Ok(progress) => self.drain(progress, ended_at_us).await,
            Err(e) => self.fail(&e),
        }
    }

    async fn upload_while_running(
        &self,
        feeder: &tokio::task::JoinHandle<u64>,
    ) -> Result<Progress, MediaError> {
        let mut progress = Progress::default();
        while !feeder.is_finished() {
            sleep(SCAN_EVERY).await;
            self.upload_ready(&mut progress, false).await?;
        }
        Ok(progress)
    }

    async fn drain(&self, mut progress: Progress, ended_at_us: i64) {
        let mut backoff = Duration::from_secs(2);
        loop {
            match self.upload_ready(&mut progress, true).await {
                Ok(()) => break,
                Err(e) if e.retryable() => {
                    self.status
                        .send_modify(|s| s.last_error = Some(e.to_string()));
                    sleep(backoff).await;
                    backoff = (backoff * 2).min(Duration::from_secs(60));
                }
                Err(e) => return self.fail(&e),
            }
        }
        let Some(video) = progress.video else {
            return;
        };
        loop {
            match self
                .media
                .finish(&video, ended_at_us.max(self.started_at_us))
                .await
            {
                Ok(()) => break,
                Err(e) if e.retryable() => sleep(backoff).await,
                Err(e) => return self.fail(&e),
            }
        }
        self.status.send_modify(|s| {
            s.finished = true;
            s.last_error = None;
        });
        let _ = tokio::fs::remove_dir_all(&self.dir).await;
    }

    /// Uploads every segment ffmpeg has finished, which is every one the
    /// playlist lists. While recording, a failure that may pass is reported
    /// and retried on the next scan; after it, the caller retries.
    async fn upload_ready(
        &self,
        progress: &mut Progress,
        final_pass: bool,
    ) -> Result<(), MediaError> {
        match self.upload_pending(progress).await {
            Ok(()) => Ok(()),
            Err(e) if e.retryable() && !final_pass => {
                self.status
                    .send_modify(|s| s.last_error = Some(e.to_string()));
                Ok(())
            }
            Err(e) => Err(e),
        }
    }

    async fn upload_pending(&self, progress: &mut Progress) -> Result<(), MediaError> {
        let text = tokio::fs::read_to_string(self.dir.join("index.m3u8"))
            .await
            .unwrap_or_default();
        let segments = parse_playlist(&text);
        self.status
            .send_modify(|s| s.segments_recorded = segments.len() as u32);
        if segments.is_empty() {
            return Ok(());
        }
        let id = match &progress.video {
            Some(id) => id.clone(),
            None => {
                let id = self
                    .media
                    .create_video(self.started_at_us, self.size.0, self.size.1)
                    .await?;
                self.status.send_modify(|s| s.video_id = Some(id.clone()));
                progress.video = Some(id.clone());
                id
            }
        };
        if !progress.init_sent {
            self.media
                .upload_init(&id, &self.dir.join("init.mp4"))
                .await?;
            progress.init_sent = true;
        }
        let mut offset_us = 0i64;
        for segment in &segments {
            if segment.seq >= progress.next {
                let file = self.dir.join(&segment.file);
                let started = self.started_at_us + offset_us;
                self.media
                    .upload_segment(&id, segment.seq, started, segment.duration_us, &file)
                    .await?;
                progress.next = segment.seq + 1;
                let _ = tokio::fs::remove_file(&file).await;
                self.status.send_modify(|s| {
                    s.segments_uploaded += 1;
                    s.last_error = None;
                });
            }
            offset_us += segment.duration_us;
        }
        Ok(())
    }

    fn fail(&self, e: &MediaError) {
        let message = if e.refuses_key() {
            "Mapache refused this upload key. The recording is kept on this PC.".to_string()
        } else {
            e.to_string()
        };
        self.status.send_modify(|s| s.last_error = Some(message));
    }
}

/// Writes one frame to ffmpeg per tick of the recording's frame clock,
/// repeating the last capture when none arrived (black before the first), so
/// the video's timeline always matches the wall clock. Returns the number of
/// frames written.
async fn feed(
    mut stdin: ChildStdin,
    mut latest: Latest,
    size: (u32, u32),
    fps: u32,
    mut stop: watch::Receiver<bool>,
    status: watch::Sender<RecordingStatus>,
) -> u64 {
    let mut packed = video::black_yuv420p(size);
    let mut written = 0u64;
    let mut stalled = true;
    let mut tick = interval(Duration::from_micros(1_000_000 / u64::from(fps)));
    tick.set_missed_tick_behavior(MissedTickBehavior::Burst);
    loop {
        tokio::select! {
            _ = stop.changed() => break,
            _ = tick.tick() => {}
        }
        if let Some(frame) = latest.fresh() {
            let buf = tokio::task::block_in_place(|| video::to_canvas(&frame, size));
            video::pack_yuv420p(&buf, size, &mut packed);
        }
        if stdin.write_all(&packed).await.is_err() {
            break;
        }
        written += 1;
        if latest.stalled() != stalled {
            stalled = latest.stalled();
            status.send_modify(|s| s.stalled = stalled);
        }
    }
    let _ = stdin.shutdown().await;
    drop(stdin);
    written
}
