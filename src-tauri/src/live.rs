use std::sync::Arc;

use livekit::options::{TrackPublishOptions, VideoCodec, VideoEncoding};
use livekit::prelude::{LocalTrack, LocalVideoTrack, Room, RoomEvent, RoomOptions, TrackSource};
use livekit::webrtc::video_frame::{VideoFrame, VideoRotation};
use livekit::webrtc::video_source::native::NativeVideoSource;
use livekit::webrtc::video_source::{RtcVideoSource, VideoResolution};
use serde::Serialize;
use tokio::sync::{broadcast, watch};

use crate::capture::{FRAME_RATE, Frame, Frames};
use crate::media::{Media, MediaError};
use crate::video;

const MAX_EDGE: u32 = 1280;
const MAX_BITRATE: u64 = 2_500_000;

#[derive(Debug, Clone, Default, Serialize)]
pub struct LiveStatus {
    pub live: bool,
    pub width: u32,
    pub height: u32,
    pub last_error: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum LiveError {
    #[error(transparent)]
    Media(#[from] MediaError),
    #[error("couldn't join the live room: {0}")]
    Room(String),
    #[error("no frames arrived from the screen capture")]
    NoFrames,
}

/// Streams captured frames to the vehicle's live room. Mapache's publish
/// grant only allows camera and microphone sources, so the screen goes out
/// as the camera track.
pub struct Live {
    status: watch::Receiver<LiveStatus>,
    task: tokio::task::JoinHandle<()>,
    room: Arc<Room>,
}

impl Live {
    pub async fn start(frames: &Frames, media: &Media) -> Result<Self, LiveError> {
        let mut rx = frames.subscribe();
        let first = tokio::time::timeout(std::time::Duration::from_secs(5), next(&mut rx))
            .await
            .ok()
            .flatten()
            .ok_or(LiveError::NoFrames)?;
        let size = video::fit(first.width, first.height, MAX_EDGE);

        let grant = media.live_grant().await?;
        let (room, events) = Room::connect(&grant.url, &grant.token, RoomOptions::default())
            .await
            .map_err(|e| LiveError::Room(e.to_string()))?;
        let room = Arc::new(room);

        let source = NativeVideoSource::new(
            VideoResolution {
                width: size.0,
                height: size.1,
            },
            true,
        );
        let track =
            LocalVideoTrack::create_video_track("screen", RtcVideoSource::Native(source.clone()));
        let options = TrackPublishOptions {
            source: TrackSource::Camera,
            video_codec: VideoCodec::H264,
            simulcast: false,
            video_encoding: Some(VideoEncoding {
                max_bitrate: MAX_BITRATE,
                max_framerate: f64::from(FRAME_RATE),
            }),
            ..Default::default()
        };
        room.local_participant()
            .publish_track(LocalTrack::Video(track), options)
            .await
            .map_err(|e| LiveError::Room(e.to_string()))?;

        let (tx, status) = watch::channel(LiveStatus {
            live: true,
            width: size.0,
            height: size.1,
            last_error: None,
        });
        let task = tokio::spawn(pump(source, rx, size, events, tx));
        Ok(Self { status, task, room })
    }

    pub fn status(&self) -> watch::Receiver<LiveStatus> {
        self.status.clone()
    }

    pub async fn stop(self) {
        self.task.abort();
        let _ = self.room.close().await;
    }
}

async fn next(rx: &mut broadcast::Receiver<Arc<Frame>>) -> Option<Arc<Frame>> {
    loop {
        match rx.recv().await {
            Ok(f) => return Some(f),
            Err(broadcast::error::RecvError::Lagged(_)) => continue,
            Err(broadcast::error::RecvError::Closed) => return None,
        }
    }
}

async fn pump(
    source: NativeVideoSource,
    mut rx: broadcast::Receiver<Arc<Frame>>,
    size: (u32, u32),
    mut events: tokio::sync::mpsc::UnboundedReceiver<RoomEvent>,
    status: watch::Sender<LiveStatus>,
) {
    loop {
        tokio::select! {
            frame = next(&mut rx) => {
                let Some(frame) = frame else { break };
                let buffer = tokio::task::block_in_place(|| video::to_i420(&frame, size));
                let vf = VideoFrame { rotation: VideoRotation::VideoRotation0, timestamp_us: frame.at_us, frame_metadata: None, buffer };
                source.capture_frame(&vf);
            }
            event = events.recv() => match event {
                Some(RoomEvent::Disconnected { reason }) => {
                    status.send_modify(|s| {
                        s.live = false;
                        s.last_error = Some(format!("the live room closed ({reason:?})"));
                    });
                    break;
                }
                Some(_) => {}
                None => break,
            },
        }
    }
    status.send_modify(|s| s.live = false);
}
