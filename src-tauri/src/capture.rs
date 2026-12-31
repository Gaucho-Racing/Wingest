use std::sync::Arc;

use tokio::sync::broadcast;

#[cfg(not(windows))]
use crate::store::CaptureTarget;

/// One captured frame, tightly packed BGRA.
pub struct Frame {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub at_us: i64,
}

pub type Frames = broadcast::Sender<Arc<Frame>>;

pub const FRAME_RATE: u32 = 30;

#[derive(Debug, thiserror::Error)]
pub enum CaptureError {
    #[cfg(windows)]
    #[error("F1 25 isn't running. Start the game, or capture the whole screen instead.")]
    GameNotFound,
    #[cfg(windows)]
    #[error("screen capture failed: {0}")]
    Failed(String),
    #[cfg(not(windows))]
    #[error("screen capture only works on Windows")]
    Unsupported,
}

pub fn channel() -> Frames {
    broadcast::channel(4).0
}

#[cfg(windows)]
pub use imp::Capture;

#[cfg(not(windows))]
pub struct Capture;

#[cfg(not(windows))]
impl Capture {
    pub fn start(_target: &CaptureTarget, _frames: Frames) -> Result<Self, CaptureError> {
        Err(CaptureError::Unsupported)
    }

    pub fn stop(self) {}
}

#[cfg(windows)]
mod imp {
    use std::sync::Arc;
    use std::time::Duration;

    use windows_capture::capture::{CaptureControl, Context, GraphicsCaptureApiHandler};
    use windows_capture::frame::Frame as WgcFrame;
    use windows_capture::graphics_capture_api::InternalCaptureControl;
    use windows_capture::monitor::Monitor;
    use windows_capture::settings::{
        ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
        GraphicsCaptureItemType, MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
    };
    use windows_capture::window::Window;

    use super::{CaptureError, FRAME_RATE, Frame, Frames};
    use crate::store::CaptureTarget;

    const GAME_PROCESSES: [&str; 2] = ["f1_25.exe", "f1_25_dx12.exe"];

    struct Handler {
        frames: Frames,
        scratch: Vec<u8>,
    }

    impl GraphicsCaptureApiHandler for Handler {
        type Flags = Frames;
        type Error = String;

        fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
            Ok(Self {
                frames: ctx.flags,
                scratch: Vec::new(),
            })
        }

        fn on_frame_arrived(
            &mut self,
            frame: &mut WgcFrame,
            _: InternalCaptureControl,
        ) -> Result<(), Self::Error> {
            if self.frames.receiver_count() == 0 {
                return Ok(());
            }
            let at_us = chrono::Utc::now().timestamp_micros();
            let (width, height) = (frame.width(), frame.height());
            let buffer = frame.buffer().map_err(|e| e.to_string())?;
            let data = buffer.as_nopadding_buffer(&mut self.scratch).to_vec();
            let _ = self.frames.send(Arc::new(Frame {
                data,
                width,
                height,
                at_us,
            }));
            Ok(())
        }
    }

    pub struct Capture {
        control: CaptureControl<Handler, String>,
    }

    impl Capture {
        pub fn start(target: &CaptureTarget, frames: Frames) -> Result<Self, CaptureError> {
            let interval = MinimumUpdateIntervalSettings::Custom(Duration::from_micros(
                1_000_000 / u64::from(FRAME_RATE),
            ));
            let control = match target {
                CaptureTarget::Game => {
                    let window = find_game().ok_or(CaptureError::GameNotFound)?;
                    Handler::start_free_threaded(settings(window, interval, frames))
                }
                CaptureTarget::Monitor => {
                    let monitor =
                        Monitor::primary().map_err(|e| CaptureError::Failed(e.to_string()))?;
                    Handler::start_free_threaded(settings(monitor, interval, frames))
                }
            };
            control
                .map(|control| Self { control })
                .map_err(|e| CaptureError::Failed(e.to_string()))
        }

        pub fn stop(self) {
            let _ = self.control.stop();
        }
    }

    fn settings<T: TryInto<GraphicsCaptureItemType>>(
        item: T,
        interval: MinimumUpdateIntervalSettings,
        frames: Frames,
    ) -> Settings<Frames, T> {
        Settings::new(
            item,
            CursorCaptureSettings::WithoutCursor,
            DrawBorderSettings::WithoutBorder,
            SecondaryWindowSettings::Default,
            interval,
            DirtyRegionSettings::Default,
            ColorFormat::Bgra8,
            frames,
        )
    }

    fn find_game() -> Option<Window> {
        Window::enumerate().ok()?.into_iter().find(|w| {
            w.process_name()
                .is_ok_and(|p| GAME_PROCESSES.contains(&p.to_ascii_lowercase().as_str()))
        })
    }
}
