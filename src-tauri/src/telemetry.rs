use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::Serialize;
use tokio::net::UdpSocket;
use tokio::sync::watch;
use tokio::time::{Instant, interval};

use crate::f1::{self, Reading};
use crate::uploader::{Signal, Uploader};

const MAX_DATAGRAM: usize = 2048;
const STATUS_EVERY: Duration = Duration::from_millis(500);
const STALE_AFTER: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Default, Serialize)]
pub struct TelemetryStatus {
    pub listening: bool,
    pub port: u16,
    pub receiving: bool,
    pub packets: u64,
    pub readings: u64,
    pub rejected_packets: u64,
    pub packet_format: Option<u16>,
    pub last_packet_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
}

/// Listens for the game's UDP telemetry and forwards the player's readings.
/// Readings are stamped with this PC's clock on arrival, since the game only
/// reports time since its session started.
pub struct Telemetry {
    status: watch::Receiver<TelemetryStatus>,
    task: tokio::task::JoinHandle<()>,
}

impl Telemetry {
    pub async fn start(port: u16, uploader: Arc<Uploader>) -> std::io::Result<Self> {
        let socket = UdpSocket::bind(SocketAddr::from((Ipv4Addr::UNSPECIFIED, port))).await?;
        let (tx, status) = watch::channel(TelemetryStatus {
            listening: true,
            port,
            ..Default::default()
        });
        let task = tokio::spawn(listen(socket, uploader, tx));
        Ok(Self { status, task })
    }

    pub fn status(&self) -> watch::Receiver<TelemetryStatus> {
        self.status.clone()
    }

    pub fn stop(self) {
        self.task.abort();
    }
}

async fn listen(socket: UdpSocket, uploader: Arc<Uploader>, tx: watch::Sender<TelemetryStatus>) {
    let mut buf = vec![0u8; MAX_DATAGRAM];
    let mut readings: Vec<Reading> = Vec::with_capacity(256);
    let mut status = tx.borrow().clone();
    let mut last_packet: Option<Instant> = None;
    let mut tick = interval(STATUS_EVERY);
    loop {
        tokio::select! {
            received = socket.recv_from(&mut buf) => {
                let len = match received {
                    Ok((len, _)) => len,
                    Err(e) => {
                        status.last_error = Some(e.to_string());
                        continue;
                    }
                };
                let now = Utc::now();
                last_packet = Some(Instant::now());
                status.packets += 1;
                status.last_packet_at = Some(now);
                match f1::decode(&buf[..len]) {
                    Ok((header, packet)) => {
                        status.packet_format = Some(header.packet_format);
                        readings.clear();
                        f1::readings(&packet, &mut readings);
                        if readings.is_empty() {
                            continue;
                        }
                        let ts = now.timestamp_micros();
                        status.readings += readings.len() as u64;
                        uploader.send(readings.iter().map(|r| Signal { name: r.name, ts, value: r.value }).collect());
                    }
                    Err(e) => {
                        status.rejected_packets += 1;
                        status.last_error = Some(e.to_string());
                    }
                }
            }
            _ = tick.tick() => {
                status.receiving = last_packet.is_some_and(|t| t.elapsed() < STALE_AFTER);
                tx.send_replace(status.clone());
            }
        }
    }
}
