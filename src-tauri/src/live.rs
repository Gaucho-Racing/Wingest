use std::sync::Arc;
use std::time::Duration;

use livekit::options::{TrackPublishOptions, VideoCodec, VideoEncoding};
use livekit::prelude::{LocalTrack, LocalVideoTrack, Room, RoomEvent, RoomOptions, TrackSource};
use livekit::webrtc::video_frame::{I420Buffer, VideoFrame, VideoRotation};
use livekit::webrtc::video_source::native::NativeVideoSource;
use livekit::webrtc::video_source::{RtcVideoSource, VideoResolution};
use serde::Serialize;
use tokio::sync::{mpsc, watch};
use tokio::time::{MissedTickBehavior, interval};

use crate::capture::{Frames, Latest};
use crate::media::{Media, MediaError};
use crate::store::Quality;
use crate::video;

#[derive(Debug, Clone, Default, Serialize)]
pub struct LiveStatus {
    pub live: bool,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate: u64,
    pub stalled: bool,
    pub last_error: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum LiveError {
    #[error(transparent)]
    Media(#[from] MediaError),
    #[error("couldn't join the live room: {0}")]
    Room(String),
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
    pub async fn start(
        frames: &Frames,
        media: &Media,
        quality: Quality,
        bitrate: u64,
    ) -> Result<Self, LiveError> {
        let size = quality.size();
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
                max_bitrate: bitrate,
                max_framerate: f64::from(quality.fps),
            }),
            ..Default::default()
        };
        if let Err(e) = room
            .local_participant()
            .publish_track(LocalTrack::Video(track), options)
            .await
        {
            let _ = room.close().await;
            return Err(LiveError::Room(e.to_string()));
        }

        let (tx, status) = watch::channel(LiveStatus {
            live: true,
            width: size.0,
            height: size.1,
            fps: quality.fps,
            bitrate,
            stalled: true,
            last_error: None,
        });
        let task = tokio::spawn(pump(
            source,
            Latest::new(frames),
            size,
            quality.fps,
            events,
            tx,
        ));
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

/// Sends a frame per tick, repeating the last capture when none arrived so
/// viewers keep a picture while the game window is minimized.
async fn pump(
    source: NativeVideoSource,
    mut latest: Latest,
    size: (u32, u32),
    fps: u32,
    mut events: mpsc::UnboundedReceiver<RoomEvent>,
    status: watch::Sender<LiveStatus>,
) {
    let mut frame = VideoFrame {
        rotation: VideoRotation::VideoRotation0,
        timestamp_us: 0,
        frame_metadata: None,
        buffer: I420Buffer::new_black(size.0, size.1),
    };
    let mut stalled = true;
    let mut tick = interval(Duration::from_micros(1_000_000 / u64::from(fps)));
    tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            _ = tick.tick() => {
                if let Some(f) = latest.fresh() {
                    frame.buffer = tokio::task::block_in_place(|| video::to_canvas(&f, size));
                }
                frame.timestamp_us = chrono::Utc::now().timestamp_micros();
                source.capture_frame(&frame);
                if latest.stalled() != stalled {
                    stalled = latest.stalled();
                    status.send_modify(|s| s.stalled = stalled);
                }
            }
            event = events.recv() => match event {
                Some(RoomEvent::Disconnected { reason }) => {
                    status.send_modify(|s| {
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
