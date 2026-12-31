use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{OnceCell, broadcast, watch};
use tokio::time::sleep;

use crate::capture::{FRAME_RATE, Frame, Frames};
use crate::media::{Media, MediaError};
use crate::video;

const MAX_EDGE: u32 = 1920;
const SEGMENT_SECONDS: u32 = 6;
const KEYFRAME_SECONDS: u32 = 2;
const SCAN_EVERY: Duration = Duration::from_secs(1);
const ENCODERS: [&str; 4] = ["h264_nvenc", "h264_qsv", "h264_amf", "h264_mf"];

#[derive(Debug, Clone, Default, Serialize)]
pub struct RecordingStatus {
    pub recording: bool,
    pub encoder: Option<String>,
    pub width: u32,
    pub height: u32,
    pub dropped_frames: u64,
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
    #[error("no frames arrived from the screen capture")]
    NoFrames,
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
    pub async fn start(frames: &Frames, media: Media, dir: PathBuf) -> Result<Self, RecorderError> {
        let mut rx = frames.subscribe();
        let first = tokio::time::timeout(Duration::from_secs(5), next_frame(&mut rx))
            .await
            .ok()
            .flatten()
            .ok_or(RecorderError::NoFrames)?;
        let encoder = encoder().await.ok_or(RecorderError::NoEncoder)?;
        let size = video::fit(first.width, first.height, MAX_EDGE);
        tokio::fs::create_dir_all(&dir)
            .await
            .map_err(|e| RecorderError::Ffmpeg(e.to_string()))?;
        let child = spawn_ffmpeg(encoder, size, &dir)?;

        let (status_tx, status) = watch::channel(RecordingStatus {
            recording: true,
            encoder: Some(encoder.to_string()),
            width: size.0,
            height: size.1,
            ..Default::default()
        });
        let (stop, stop_rx) = watch::channel(false);
        let job = Job {
            media,
            dir,
            size,
            started_at_us: first.at_us,
            status: status_tx,
        };
        let task = tokio::spawn(job.run(child, rx, first, stop_rx));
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

async fn next_frame(rx: &mut broadcast::Receiver<Arc<Frame>>) -> Option<Arc<Frame>> {
    loop {
        match rx.recv().await {
            Ok(f) => return Some(f),
            Err(broadcast::error::RecvError::Lagged(_)) => continue,
            Err(broadcast::error::RecvError::Closed) => return None,
        }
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
            for name in ENCODERS {
                let ok = command()
                    .args([
                        "-hide_banner",
                        "-loglevel",
                        "error",
                        "-f",
                        "lavfi",
                        "-i",
                        "color=c=black:s=256x256:r=30",
                    ])
                    .args([
                        "-frames:v",
                        "5",
                        "-pix_fmt",
                        "nv12",
                        "-c:v",
                        name,
                        "-f",
                        "null",
                        "-",
                    ])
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

fn encoder_args(encoder: &str) -> &'static [&'static str] {
    match encoder {
        "h264_nvenc" => &[
            "-preset", "p4", "-rc", "vbr", "-b:v", "8M", "-maxrate", "12M", "-bufsize", "16M",
        ],
        "h264_qsv" => &["-preset", "medium", "-b:v", "8M", "-maxrate", "12M"],
        "h264_amf" => &[
            "-quality", "balanced", "-rc", "vbr_peak", "-b:v", "8M", "-maxrate", "12M",
        ],
        _ => &["-b:v", "8M", "-rate_control", "cbr"],
    }
}

fn spawn_ffmpeg(encoder: &str, size: (u32, u32), dir: &Path) -> Result<Child, RecorderError> {
    let gop = (FRAME_RATE * KEYFRAME_SECONDS).to_string();
    command()
        .args(["-hide_banner", "-loglevel", "error"])
        .args([
            "-f",
            "rawvideo",
            "-pix_fmt",
            "yuv420p",
            "-video_size",
            &format!("{}x{}", size.0, size.1),
        ])
        .args(["-use_wallclock_as_timestamps", "1", "-i", "pipe:0"])
        .args([
            "-vf",
            "format=nv12",
            "-fps_mode",
            "cfr",
            "-r",
            &FRAME_RATE.to_string(),
        ])
        .args(["-c:v", encoder])
        .args(encoder_args(encoder))
        .args(["-g", &gop, "-bf", "0"])
        .args([
            "-force_key_frames",
            &format!("expr:gte(t,n_forced*{KEYFRAME_SECONDS})"),
        ])
        .args([
            "-f",
            "hls",
            "-hls_time",
            &SEGMENT_SECONDS.to_string(),
            "-hls_list_size",
            "0",
        ])
        .args([
            "-hls_segment_type",
            "fmp4",
            "-hls_fmp4_init_filename",
            "init.mp4",
        ])
        .args(["-hls_flags", "independent_segments"])
        .arg("-hls_segment_filename")
        .arg(dir.join("%08d.m4s"))
        .arg(dir.join("index.m3u8"))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| RecorderError::Ffmpeg(e.to_string()))
}

struct Segment {
    seq: u32,
    duration_us: i64,
    file: String,
}

struct Playlist {
    segments: Vec<Segment>,
}

fn parse_playlist(text: &str) -> Playlist {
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
    Playlist { segments }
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
    started_at_us: i64,
    status: watch::Sender<RecordingStatus>,
}

impl Job {
    async fn run(
        self,
        mut child: Child,
        rx: broadcast::Receiver<Arc<Frame>>,
        first: Arc<Frame>,
        stop: watch::Receiver<bool>,
    ) {
        let stdin = child.stdin.take().expect("stdin is piped");
        let status = self.status.clone();
        let size = self.size;
        let feeder = tokio::spawn(feed(stdin, rx, first, size, stop, status));

        let uploaded = self.upload_while_running(&feeder).await;
        let ended_at_us = feeder.await.unwrap_or(self.started_at_us);
        let _ = child.wait().await;
        self.status.send_modify(|s| s.recording = false);

        match uploaded {
            Ok(progress) => self.drain(progress, ended_at_us).await,
            Err(e) => self.fail(&e),
        }
    }

    async fn upload_while_running(
        &self,
        feeder: &tokio::task::JoinHandle<i64>,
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
        let playlist = parse_playlist(&text);
        self.status
            .send_modify(|s| s.segments_recorded = playlist.segments.len() as u32);
        if playlist.segments.is_empty() {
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
        for segment in &playlist.segments {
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

/// Pipes frames into ffmpeg until stopped, returning when the last one was
/// captured. Frames that don't match the recording's size (the game window
/// was resized) are scaled to it.
async fn feed(
    mut stdin: ChildStdin,
    mut rx: broadcast::Receiver<Arc<Frame>>,
    first: Arc<Frame>,
    size: (u32, u32),
    mut stop: watch::Receiver<bool>,
    status: watch::Sender<RecordingStatus>,
) -> i64 {
    let mut packed = Vec::new();
    let mut last_at = first.at_us;
    let mut frame = Some(first);
    loop {
        if let Some(f) = frame.take() {
            let buf = tokio::task::block_in_place(|| video::to_i420(&f, size));
            video::pack_yuv420p(&buf, size, &mut packed);
            if let Err(e) = stdin.write_all(&packed).await {
                status.send_modify(|s| s.last_error = Some(format!("ffmpeg stopped: {e}")));
                break;
            }
            last_at = f.at_us;
        }
        tokio::select! {
            _ = stop.changed() => break,
            received = rx.recv() => match received {
                Ok(f) => frame = Some(f),
                Err(broadcast::error::RecvError::Lagged(n)) => status.send_modify(|s| s.dropped_frames += n),
                Err(broadcast::error::RecvError::Closed) => break,
            },
        }
    }
    let _ = stdin.shutdown().await;
    drop(stdin);
    last_at
}
