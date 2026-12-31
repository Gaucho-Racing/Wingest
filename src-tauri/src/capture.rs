use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::broadcast;

#[cfg(not(windows))]
use crate::store::CaptureTarget;

/// One captured frame, tightly packed BGRA.
pub struct Frame {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

pub type Frames = broadcast::Sender<Arc<Frame>>;

#[derive(Debug, thiserror::Error)]
pub enum CaptureError {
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

const STALL_AFTER: Duration = Duration::from_secs(2);

/// The newest captured frame. Outputs run on their own clock and repeat the
/// last frame when capture stops delivering, as it does while the game window
/// is minimized.
pub struct Latest {
    rx: broadcast::Receiver<Arc<Frame>>,
    at: Option<Instant>,
}

impl Latest {
    pub fn new(frames: &Frames) -> Self {
        Self {
            rx: frames.subscribe(),
            at: None,
        }
    }

    /// Takes the newest frame that arrived since the last call, if any.
    pub fn fresh(&mut self) -> Option<Arc<Frame>> {
        let mut fresh = None;
        loop {
            match self.rx.try_recv() {
                Ok(f) => fresh = Some(f),
                Err(broadcast::error::TryRecvError::Lagged(_)) => continue,
                Err(_) => break,
            }
        }
        if fresh.is_some() {
            self.at = Some(Instant::now());
        }
        fresh
    }

    pub fn stalled(&self) -> bool {
        self.at.is_none_or(|t| t.elapsed() > STALL_AFTER)
    }
}

#[cfg(windows)]
pub use imp::Capture;

#[cfg(not(windows))]
pub struct Capture;

#[cfg(not(windows))]
impl Capture {
    pub fn start(
        _target: &CaptureTarget,
        _fps: u32,
        _frames: Frames,
    ) -> Result<Self, CaptureError> {
        Err(CaptureError::Unsupported)
    }

    pub fn stop(self) {}
}

#[cfg(windows)]
mod imp {
    use std::collections::HashMap;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread::{self, JoinHandle};
    use std::time::Duration;

    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GWL_STYLE, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId,
        IsIconic, IsWindowVisible, WS_CHILD,
    };
    use windows::core::{BOOL, PWSTR};
    use windows_capture::capture::{CaptureControl, Context, GraphicsCaptureApiHandler};
    use windows_capture::frame::Frame as WgcFrame;
    use windows_capture::graphics_capture_api::InternalCaptureControl;
    use windows_capture::monitor::Monitor;
    use windows_capture::settings::{
        ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
        GraphicsCaptureItemType, MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
    };
    use windows_capture::window::Window;

    use super::{CaptureError, Frame, Frames};
    use crate::store::CaptureTarget;

    const GAME_PROCESSES: [&str; 2] = ["f1_25.exe", "f1_25_dx12.exe"];
    const RESCAN_EVERY: Duration = Duration::from_secs(1);

    type Control = CaptureControl<Handler, String>;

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
            let (width, height) = (frame.width(), frame.height());
            let buffer = frame.buffer().map_err(|e| e.to_string())?;
            let data = buffer.as_nopadding_buffer(&mut self.scratch).to_vec();
            let _ = self.frames.send(Arc::new(Frame {
                data,
                width,
                height,
            }));
            Ok(())
        }
    }

    pub struct Capture(Inner);

    enum Inner {
        Monitor(Control),
        Game {
            stop: Arc<AtomicBool>,
            follower: JoinHandle<()>,
        },
    }

    impl Capture {
        /// Game capture never fails to start: it waits for F1 25 and attaches
        /// to its window whenever one is on screen, so starting the game late,
        /// minimizing it, or the game recreating its window are all survived.
        pub fn start(
            target: &CaptureTarget,
            fps: u32,
            frames: Frames,
        ) -> Result<Self, CaptureError> {
            let interval = MinimumUpdateIntervalSettings::Custom(Duration::from_micros(
                1_000_000 / u64::from(fps.max(1)),
            ));
            match target {
                CaptureTarget::Game => {
                    let stop = Arc::new(AtomicBool::new(false));
                    let flag = stop.clone();
                    let follower = thread::Builder::new()
                        .name("game-capture".into())
                        .spawn(move || follow_game(interval, frames, &flag))
                        .map_err(|e| CaptureError::Failed(e.to_string()))?;
                    Ok(Self(Inner::Game { stop, follower }))
                }
                CaptureTarget::Monitor => {
                    let monitor =
                        Monitor::primary().map_err(|e| CaptureError::Failed(e.to_string()))?;
                    Handler::start_free_threaded(settings(monitor, interval, frames))
                        .map(|control| Self(Inner::Monitor(control)))
                        .map_err(|e| CaptureError::Failed(e.to_string()))
                }
            }
        }

        pub fn stop(self) {
            match self.0 {
                Inner::Monitor(control) => {
                    let _ = control.stop();
                }
                Inner::Game { stop, follower } => {
                    stop.store(true, Ordering::Relaxed);
                    follower.thread().unpark();
                    let _ = follower.join();
                }
            }
        }
    }

    fn follow_game(interval: MinimumUpdateIntervalSettings, frames: Frames, stop: &AtomicBool) {
        let mut attached: Option<(isize, Control)> = None;
        while !stop.load(Ordering::Relaxed) {
            let windows = game_windows();
            let keep = attached
                .as_ref()
                .is_some_and(|(hwnd, c)| !c.is_finished() && windows.contains(hwnd));
            if !keep {
                if let Some((_, control)) = attached.take() {
                    let _ = control.stop();
                }
                if let Some(&hwnd) = windows.first() {
                    let window = Window::from_raw_hwnd(hwnd as *mut _);
                    match Handler::start_free_threaded(settings(window, interval, frames.clone())) {
                        Ok(control) => attached = Some((hwnd, control)),
                        Err(e) => tracing::debug!("couldn't capture the F1 25 window: {e}"),
                    }
                }
            }
            thread::park_timeout(RESCAN_EVERY);
        }
        if let Some((_, control)) = attached {
            let _ = control.stop();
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

    /// The game's visible top-level windows, best capture candidate first:
    /// on-screen before minimized, then largest.
    fn game_windows() -> Vec<isize> {
        let mut all: Vec<HWND> = Vec::new();
        unsafe extern "system" fn collect(hwnd: HWND, out: LPARAM) -> BOOL {
            let all = unsafe { &mut *(out.0 as *mut Vec<HWND>) };
            all.push(hwnd);
            BOOL(1)
        }
        if unsafe { EnumWindows(Some(collect), LPARAM(&mut all as *mut _ as isize)) }.is_err() {
            return Vec::new();
        }

        let mut names: HashMap<u32, bool> = HashMap::new();
        let mut found: Vec<(bool, i64, isize)> = all
            .into_iter()
            .filter(|&hwnd| unsafe { IsWindowVisible(hwnd) }.as_bool())
            .filter(|&hwnd| {
                let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as u32;
                style & WS_CHILD.0 == 0
            })
            .filter(|&hwnd| {
                let mut pid = 0u32;
                unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
                *names.entry(pid).or_insert_with(|| is_game_process(pid))
            })
            .map(|hwnd| {
                let minimized = unsafe { IsIconic(hwnd) }.as_bool();
                let mut rect = RECT::default();
                let area = match unsafe { GetWindowRect(hwnd, &mut rect) } {
                    Ok(()) => i64::from(rect.right - rect.left) * i64::from(rect.bottom - rect.top),
                    Err(_) => 0,
                };
                (minimized, -area, hwnd.0 as isize)
            })
            .collect();
        found.sort();
        found.into_iter().map(|(_, _, hwnd)| hwnd).collect()
    }

    /// Uses the limited query right, which anti-cheat protected processes
    /// still grant, unlike the read access windows-capture asks for.
    fn is_game_process(pid: u32) -> bool {
        let Ok(process) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
        else {
            return false;
        };
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let queried = unsafe {
            QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
            )
        };
        let _ = unsafe { CloseHandle(process) };
        if queried.is_err() {
            return false;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        let exe = path
            .rsplit('\\')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        GAME_PROCESSES.contains(&exe.as_str())
    }
}
