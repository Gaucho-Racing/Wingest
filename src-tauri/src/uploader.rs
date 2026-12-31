use std::collections::VecDeque;
use std::time::Duration;

use bytes::Bytes;
use rumqttc::Transport;
use rumqttc::v5::mqttbytes::QoS;
use rumqttc::v5::mqttbytes::v5::{ConnectReturnCode, Packet, PublishProperties};
use rumqttc::v5::{AsyncClient, ConnectionError, Event, EventLoop, MqttOptions};
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, watch};
use tokio::time::{Instant, MissedTickBehavior, interval, sleep};

use crate::config::MqttEndpoint;

const FLUSH_EVERY: Duration = Duration::from_millis(100);
const MAX_SIGNALS_PER_MESSAGE: usize = 5_000;
const MAX_QUEUED_SIGNALS: usize = 3_000_000;
const MAX_IN_FLIGHT: usize = 32;
const KEEP_ALIVE: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Signal {
    pub name: &'static str,
    pub ts: i64,
    pub value: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkState {
    #[default]
    Connecting,
    Connected,
    Reconnecting,
    Refused,
    Stopped,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct UploadStatus {
    pub state: LinkState,
    pub queued: usize,
    pub sent: u64,
    pub dropped: u64,
    pub rejected: u64,
    pub last_error: Option<String>,
}

#[derive(Deserialize)]
struct Report {
    message: Option<String>,
    kind: Option<String>,
    #[serde(default)]
    rejected: u64,
}

/// Publishes readings for one upload key over MQTT, batching them every
/// [`FLUSH_EVERY`]. Readings queue in memory while the broker is away and the
/// oldest are dropped past [`MAX_QUEUED_SIGNALS`], since a stale lap is worth
/// less than the live one.
pub struct Uploader {
    tx: mpsc::UnboundedSender<Vec<Signal>>,
    status: watch::Receiver<UploadStatus>,
    stop: watch::Sender<bool>,
    task: tokio::task::JoinHandle<()>,
}

impl Uploader {
    pub fn start(endpoint: MqttEndpoint, key_id: &str, api_key: &str) -> Self {
        let mut opts = MqttOptions::new(format!("{key_id}-wingest"), endpoint.host, endpoint.port);
        opts.set_credentials(key_id, api_key)
            .set_keep_alive(KEEP_ALIVE)
            .set_clean_start(true);
        opts.set_max_packet_size(Some(4 << 20));
        if endpoint.tls {
            opts.set_transport(Transport::tls_with_default_config());
        }
        let (client, events) = AsyncClient::new(opts, MAX_IN_FLIGHT * 2);
        let (tx, rx) = mpsc::unbounded_channel();
        let (status_tx, status) = watch::channel(UploadStatus::default());
        let (stop, stop_rx) = watch::channel(false);
        let link = Link {
            client,
            signals_topic: format!("ingest/{key_id}/signals"),
            errors_topic: format!("ingest/{key_id}/errors"),
            queue: VecDeque::new(),
            in_flight: 0,
            seq: 0,
            status: UploadStatus::default(),
            status_tx,
        };
        let task = tokio::spawn(link.run(events, rx, stop_rx));
        Self {
            tx,
            status,
            stop,
            task,
        }
    }

    pub fn send(&self, signals: Vec<Signal>) {
        if !signals.is_empty() {
            let _ = self.tx.send(signals);
        }
    }

    pub fn status(&self) -> watch::Receiver<UploadStatus> {
        self.status.clone()
    }

    /// Gives queued readings a few seconds to reach the broker, then disconnects.
    pub async fn stop(self) {
        let _ = self.stop.send(true);
        let _ = tokio::time::timeout(Duration::from_secs(5), self.task).await;
    }
}

struct Link {
    client: AsyncClient,
    signals_topic: String,
    errors_topic: String,
    queue: VecDeque<Signal>,
    in_flight: usize,
    seq: u64,
    status: UploadStatus,
    status_tx: watch::Sender<UploadStatus>,
}

enum LinkEvent {
    Packet(Box<Packet>),
    Failed { message: String, refused: bool },
}

/// Drives the MQTT event loop on its own task. `EventLoop::poll` connects
/// inline, so cancelling it (as a `select!` arm losing to a busy telemetry
/// channel would) restarts the TCP and TLS handshake every time and never
/// connects.
async fn drive(mut events: EventLoop, tx: mpsc::Sender<LinkEvent>) {
    let mut attempt = 0u32;
    loop {
        let event = match events.poll().await {
            Ok(Event::Incoming(packet)) => {
                if matches!(&packet, Packet::ConnAck(ack) if ack.code == ConnectReturnCode::Success)
                {
                    attempt = 0;
                }
                LinkEvent::Packet(Box::new(packet))
            }
            Ok(Event::Outgoing(_)) => continue,
            Err(e) => {
                let refused = refuses_credentials(&e);
                let failed = LinkEvent::Failed {
                    message: e.to_string(),
                    refused,
                };
                if tx.send(failed).await.is_err() || refused {
                    return;
                }
                let backoff = Duration::from_secs(2u64.pow(attempt.min(5)).min(30));
                attempt += 1;
                sleep(backoff).await;
                continue;
            }
        };
        if tx.send(event).await.is_err() {
            return;
        }
    }
}

impl Link {
    async fn run(
        mut self,
        events: EventLoop,
        mut rx: mpsc::UnboundedReceiver<Vec<Signal>>,
        mut stop: watch::Receiver<bool>,
    ) {
        let (event_tx, mut link_events) = mpsc::channel(256);
        let driver = tokio::spawn(drive(events, event_tx));
        let mut tick = interval(FLUSH_EVERY);
        tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let mut stopping_until: Option<Instant> = None;

        loop {
            if let Some(deadline) = stopping_until {
                let drained = self.queue.is_empty() && self.in_flight == 0;
                if drained
                    || Instant::now() >= deadline
                    || self.status.state != LinkState::Connected
                {
                    break;
                }
            }
            tokio::select! {
                Some(batch) = rx.recv() => self.enqueue(batch),
                _ = tick.tick() => {
                    self.flush();
                    self.publish_status();
                }
                _ = stop.changed(), if stopping_until.is_none() => {
                    stopping_until = Some(Instant::now() + Duration::from_secs(3));
                }
                Some(event) = link_events.recv() => {
                    match event {
                        LinkEvent::Packet(packet) => self.on_packet(*packet),
                        LinkEvent::Failed { refused: true, .. } => {
                            self.refuse("The broker refused this upload key. Reconnect the vehicle to get a new one.");
                        }
                        LinkEvent::Failed { message, .. } => {
                            self.in_flight = 0;
                            self.status.last_error = Some(message);
                            self.status.state = LinkState::Reconnecting;
                        }
                    }
                    if self.status.state == LinkState::Refused {
                        driver.abort();
                    }
                    self.publish_status();
                }
            }
        }
        let _ = self.client.try_disconnect();
        tokio::time::sleep(Duration::from_millis(200)).await;
        driver.abort();
        self.status.state = LinkState::Stopped;
        self.publish_status();
    }

    fn on_packet(&mut self, packet: Packet) {
        match packet {
            Packet::ConnAck(ack) if ack.code == ConnectReturnCode::Success => {
                self.status.state = LinkState::Connected;
                self.status.last_error = None;
                self.in_flight = 0;
                let _ = self
                    .client
                    .try_subscribe(self.errors_topic.clone(), QoS::AtLeastOnce);
                self.flush();
            }
            Packet::PubAck(_) => {
                self.in_flight = self.in_flight.saturating_sub(1);
            }
            Packet::Publish(p) if p.topic == self.errors_topic.as_bytes() => {
                if let Ok(report) = serde_json::from_slice::<Report>(&p.payload) {
                    self.status.rejected += report.rejected;
                    if report.kind.as_deref() == Some("credential") {
                        self.refuse("Mapache refused this upload key. Reconnect the vehicle to get a new one.");
                    } else if let Some(message) = report.message {
                        self.status.last_error = Some(message);
                    }
                }
            }
            _ => {}
        }
    }

    fn refuse(&mut self, message: &str) {
        self.status.state = LinkState::Refused;
        self.status.last_error = Some(message.to_string());
    }

    fn enqueue(&mut self, batch: Vec<Signal>) {
        self.queue.extend(batch);
        let over = self.queue.len().saturating_sub(MAX_QUEUED_SIGNALS);
        if over > 0 {
            self.queue.drain(..over);
            self.status.dropped += over as u64;
        }
    }

    fn flush(&mut self) {
        while self.status.state == LinkState::Connected
            && self.in_flight < MAX_IN_FLIGHT
            && !self.queue.is_empty()
        {
            let n = self.queue.len().min(MAX_SIGNALS_PER_MESSAGE);
            let signals: Vec<Signal> = self.queue.iter().take(n).copied().collect();
            let payload = serde_json::to_vec(&serde_json::json!({ "signals": signals }))
                .expect("signals serialize");
            self.seq += 1;
            let props = PublishProperties {
                correlation_data: Some(Bytes::from(self.seq.to_string())),
                content_type: Some("application/json".into()),
                ..Default::default()
            };
            match self.client.try_publish_with_properties(
                self.signals_topic.clone(),
                QoS::AtLeastOnce,
                false,
                payload,
                props,
            ) {
                Ok(()) => {
                    self.queue.drain(..n);
                    self.in_flight += 1;
                    self.status.sent += n as u64;
                }
                Err(_) => break,
            }
        }
    }

    fn publish_status(&mut self) {
        self.status.queued = self.queue.len();
        self.status_tx.send_replace(self.status.clone());
    }
}

fn refuses_credentials(e: &ConnectionError) -> bool {
    matches!(
        e,
        ConnectionError::ConnectionRefused(
            ConnectReturnCode::BadUserNamePassword
                | ConnectReturnCode::NotAuthorized
                | ConnectReturnCode::Banned
                | ConnectReturnCode::ClientIdentifierNotValid
        )
    )
}
