use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use nvml_wrapper::Nvml;
use nvml_wrapper::enum_wrappers::device::{Clock, TemperatureSensor};
use sysinfo::{MemoryRefreshKind, Pid, ProcessRefreshKind, ProcessesToUpdate, System};

use crate::uploader::{Signal, Uploader};

const SAMPLE_EVERY: Duration = Duration::from_secs(1);
const GAME_PROCESSES: [&str; 2] = ["f1_25.exe", "f1_25_dx12.exe"];

/// Samples this PC's CPU, memory, and NVIDIA GPU once a second and sends
/// them as `pc.*` signals alongside the game's telemetry.
pub struct PcStats {
    stop: Arc<AtomicBool>,
    sampler: JoinHandle<()>,
}

impl PcStats {
    pub fn start(uploader: Arc<Uploader>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let sampler = thread::Builder::new()
            .name("pc-stats".into())
            .spawn(move || sample(&uploader, &flag))
            .expect("spawn the pc stats thread");
        Self { stop, sampler }
    }

    /// Stops sampling and waits for the sampler to let go of the uploader.
    pub async fn stop(self) {
        self.stop.store(true, Ordering::Relaxed);
        self.sampler.thread().unpark();
        let _ = tokio::task::spawn_blocking(move || self.sampler.join()).await;
    }
}

fn sample(uploader: &Uploader, stop: &AtomicBool) {
    let Ok(mut system) = System::new() else {
        tracing::warn!("couldn't read system stats");
        return;
    };
    let nvml = Nvml::init()
        .inspect_err(|e| tracing::info!("no NVIDIA GPU stats: {e}"))
        .ok();
    let own = sysinfo::get_current_pid().ok();
    // CPU usage is a difference between refreshes, so prime it once.
    system.refresh_cpu_usage();
    while !stop.load(Ordering::Relaxed) {
        thread::park_timeout(SAMPLE_EVERY);
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let ts = chrono::Utc::now().timestamp_micros();
        let mut out = Vec::with_capacity(64);
        let mut push = |name: &'static str, value: f64| {
            if value.is_finite() {
                out.push(Signal { name, ts, value });
            }
        };
        system_stats(&mut system, own, &mut push);
        if let Some(nvml) = &nvml {
            gpu_stats(nvml, &mut push);
        }
        uploader.send(out);
    }
}

fn system_stats(system: &mut System, own: Option<Pid>, push: &mut impl FnMut(&'static str, f64)) {
    system.refresh_cpu_usage();
    system.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_cpu().with_memory(),
    );

    let cores = system.cpus();
    push("pc.cpu.usage", f64::from(system.global_cpu_usage()));
    for (name, cpu) in core_names(cores.len()).iter().zip(cores) {
        push(name, f64::from(cpu.usage()));
    }
    push("pc.memory.used", system.used_memory() as f64);
    push("pc.memory.total", system.total_memory() as f64);

    // A process's CPU usage is a share of one core; dividing by the core
    // count makes it a share of the whole CPU like pc.cpu.usage.
    let share = |usage: f32| f64::from(usage) / cores.len().max(1) as f64;
    let game = system.processes().values().find(|p| {
        GAME_PROCESSES.contains(&p.name().to_string_lossy().to_ascii_lowercase().as_str())
    });
    push("pc.game.running", if game.is_some() { 1.0 } else { 0.0 });
    if let Some(game) = game {
        push("pc.game.cpu", share(game.cpu_usage()));
        push("pc.game.memory", game.memory() as f64);
    }
    if let Some(me) = own.and_then(|pid| system.process(pid)) {
        push("pc.wingest.cpu", share(me.cpu_usage()));
        push("pc.wingest.memory", me.memory() as f64);
    }
}

fn gpu_stats(nvml: &Nvml, push: &mut impl FnMut(&'static str, f64)) {
    let Ok(gpu) = nvml.device_by_index(0) else {
        return;
    };
    if let Ok(u) = gpu.utilization_rates() {
        push("pc.gpu.usage", f64::from(u.gpu));
        push("pc.gpu.memory_bus_usage", f64::from(u.memory));
    }
    if let Ok(u) = gpu.encoder_utilization() {
        push("pc.gpu.encoder_usage", f64::from(u.utilization));
    }
    if let Ok(u) = gpu.decoder_utilization() {
        push("pc.gpu.decoder_usage", f64::from(u.utilization));
    }
    if let Ok(m) = gpu.memory_info() {
        push("pc.gpu.vram_used", m.used as f64);
        push("pc.gpu.vram_total", m.total as f64);
    }
    if let Ok(t) = gpu.temperature(TemperatureSensor::Gpu) {
        push("pc.gpu.temperature", f64::from(t));
    }
    if let Ok(mw) = gpu.power_usage() {
        push("pc.gpu.power", f64::from(mw) / 1000.0);
    }
    if let Ok(mhz) = gpu.clock_info(Clock::Graphics) {
        push("pc.gpu.clock_graphics", f64::from(mhz));
    }
    if let Ok(mhz) = gpu.clock_info(Clock::Memory) {
        push("pc.gpu.clock_memory", f64::from(mhz));
    }
    if let Ok(pct) = gpu.fan_speed(0) {
        push("pc.gpu.fan", f64::from(pct));
    }
}

/// `pc.cpu.core_usage.<n>` for each core. Signal names are static, and the
/// core count never changes while Wingest runs, so they are leaked once.
fn core_names(count: usize) -> &'static [&'static str] {
    static NAMES: OnceLock<Vec<&'static str>> = OnceLock::new();
    NAMES.get_or_init(|| {
        (0..count)
            .map(|i| &*Box::leak(format!("pc.cpu.core_usage.{i}").into_boxed_str()))
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_cpu_and_memory() {
        let mut system = System::new().unwrap();
        system.refresh_cpu_usage();
        thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
        let mut got = Vec::new();
        system_stats(
            &mut system,
            sysinfo::get_current_pid().ok(),
            &mut |name, value| {
                got.push((name, value));
            },
        );
        let value = |name: &str| got.iter().find(|(n, _)| *n == name).map(|(_, v)| *v);
        assert!(value("pc.cpu.usage").is_some_and(|v| (0.0..=100.0).contains(&v)));
        assert!(value("pc.cpu.core_usage.0").is_some());
        assert!(value("pc.memory.total").is_some_and(|v| v > 0.0));
        assert!(value("pc.wingest.memory").is_some_and(|v| v > 0.0));
        assert_eq!(value("pc.game.running"), Some(0.0));
    }
}
