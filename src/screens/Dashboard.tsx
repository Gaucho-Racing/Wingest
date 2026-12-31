import { useEffect, useRef, useState, type ReactNode } from "react";
import { CircleAlert, Circle, ExternalLink, Pause, Play, Radio, Square } from "lucide-react";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  api,
  appUrl,
  message,
  serverLabel,
  type AppInfo,
  type CaptureTarget,
  type Org,
  type Status,
  type Vehicle,
} from "../lib/api";
import { Wordmark } from "../components/Wordmark";
import { StatusLabel, type Tone } from "../components/StatusLabel";

interface Props {
  info: AppInfo;
  onChangeVehicle: () => void;
  onReload: () => Promise<void>;
  onSignOut: () => void;
}

const POLL_MS = 500;
const formats: Record<number, string> = { 2025: "F1 25", 2026: "F1 25 Season Pack" };

export function Dashboard({ info, onChangeVehicle, onReload, onSignOut }: Props) {
  const [status, setStatus] = useState<Status | null>(null);
  const [rate, setRate] = useState(0);
  const [org, setOrg] = useState<Org | null>(null);
  const [vehicle, setVehicle] = useState<Vehicle | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState<string | null>(null);
  const last = useRef<{ readings: number; at: number } | null>(null);

  useEffect(() => {
    const orgId = info.prefs.org_id!;
    Promise.all([api.orgs(), api.vehicles(orgId)])
      .then(([orgs, vehicles]) => {
        setOrg(orgs.find((o) => o.id === orgId) ?? null);
        setVehicle(vehicles.find((v) => v.id === info.prefs.vehicle_id) ?? null);
      })
      .catch(() => {});
  }, [info.prefs.org_id, info.prefs.vehicle_id]);

  useEffect(() => {
    let alive = true;
    const tick = async () => {
      try {
        const s = await api.status();
        if (!alive) return;
        setStatus(s);
        const readings = s.telemetry?.readings ?? 0;
        const now = performance.now();
        if (last.current && now > last.current.at) {
          const delta = Math.max(0, readings - last.current.readings);
          setRate((delta * 1000) / (now - last.current.at));
        }
        last.current = { readings, at: now };
      } catch {
        // The next tick retries.
      }
    };
    void tick();
    const id = setInterval(tick, POLL_MS);
    return () => {
      alive = false;
      clearInterval(id);
    };
  }, []);

  async function run(key: string, action: () => Promise<unknown>) {
    setPending(key);
    setError(null);
    try {
      await action();
      await onReload();
    } catch (e) {
      setError(message(e));
    } finally {
      setPending(null);
    }
  }

  const t = status?.telemetry ?? null;
  const u = status?.upload ?? null;
  const rec = status?.recording ?? null;
  const live = status?.live ?? null;
  const recording = !!rec?.recording;
  const uploadingTail = !!rec && !rec.recording && !rec.finished && !rec.last_error;
  const streaming = !!t;

  const vehicleUrl =
    org && vehicle ? `${appUrl[info.server]}/${org.slug}/${vehicle.slug}/live` : appUrl[info.server];

  return (
    <div className="app">
      <header className="topbar">
        <div className="row" style={{ gap: 20 }}>
          <Wordmark />
          <div className="scope">
            <span className="muted">{org?.name ?? "…"}</span>
            <span className="sep">/</span>
            <span>{vehicle?.name ?? "…"}</span>
            <span className="sep">·</span>
            <span className="subtle">{serverLabel[info.server]}</span>
          </div>
        </div>
        <div className="row">
          <button className="btn ghost" onClick={() => void openUrl(vehicleUrl)}>
            <ExternalLink />
            Open in Mapache
          </button>
          <button className="btn" onClick={onChangeVehicle} disabled={recording || !!live}>
            Change vehicle
          </button>
          <button className="link" onClick={onSignOut}>
            Sign out
          </button>
        </div>
      </header>

      <main className="content">
        {error && (
          <div className="notice panel full">
            <CircleAlert />
            <span>{error}</span>
          </div>
        )}

        <Panel
          title="Telemetry"
          channel={`UDP :${info.prefs.udp_port}`}
          meta={<StatusLabel {...telemetryTone(status, streaming)} />}
          action={
            streaming ? (
              <button className="btn" disabled={pending === "stream"} onClick={() => run("stream", api.stopStreaming)}>
                <Pause />
                Pause
              </button>
            ) : (
              <button
                className="btn primary"
                disabled={pending === "stream"}
                onClick={() => run("stream", api.startStreaming)}
              >
                <Play />
                Start
              </button>
            )
          }
        >
          <div className="stats">
            <Stat label="Signals/s" value={streaming ? Math.round(rate).toLocaleString() : "–"} />
            <Stat label="Packets" value={t ? t.packets.toLocaleString() : "–"} />
            <Stat label="Game" value={t?.packet_format ? (formats[t.packet_format] ?? `${t.packet_format}`) : "–"} />
          </div>
          {streaming && !t?.receiving && (
            <p className="hint">
              In F1 25, open <b>Settings → Telemetry settings</b> and set <b>UDP telemetry</b> to On,{" "}
              <b>UDP broadcast mode</b> to Off, <b>UDP IP address</b> to <span className="mono">127.0.0.1</span>,{" "}
              <b>UDP port</b> to <span className="mono">{info.prefs.udp_port}</span>, and <b>UDP format</b> to 2025.
            </p>
          )}
          {t?.last_error && t.rejected_packets > 0 && (
            <p className="subtle mono" style={{ fontSize: 12 }}>
              {t.rejected_packets.toLocaleString()} packets skipped · {t.last_error}
            </p>
          )}
          <PortField port={info.prefs.udp_port} onSave={(p) => run("port", () => api.setUdpPort(p))} />
        </Panel>

        <Panel title="Upload" channel="MQTT" meta={<StatusLabel {...uploadTone(status)} />}>
          <div className="stats">
            <Stat label="Sent" value={u ? u.sent.toLocaleString() : "–"} />
            <Stat label="Queued" value={u ? u.queued.toLocaleString() : "–"} />
            <Stat label="Rejected" value={u ? (u.rejected + u.dropped).toLocaleString() : "–"} />
          </div>
          {u?.last_error && u.state !== "connected" && <p className="error">{u.last_error}</p>}
          {u?.state === "refused" && (
            <div className="row">
              <button
                className="btn"
                disabled={pending === "key"}
                onClick={() => run("key", () => api.setUpDevice(info.prefs.org_id!, info.prefs.vehicle_id!))}
              >
                Get a new upload key
              </button>
            </div>
          )}
          {u?.dropped ? (
            <p className="subtle">
              {u.dropped.toLocaleString()} readings were dropped while Mapache was unreachable for too long.
            </p>
          ) : null}
        </Panel>

        <Panel
          full
          title="Video"
          channel={rec?.encoder ? `${rec.encoder} · ${rec.width}×${rec.height}` : undefined}
          meta={<StatusLabel {...videoTone(status)} live={!!live?.live || recording} />}
        >
          {!info.capture_supported && (
            <div className="notice warning">
              <CircleAlert />
              <span>Screen recording and live video only work on Windows.</span>
            </div>
          )}
          <div className="row between">
            <CaptureChoice
              value={info.prefs.capture_target}
              disabled={!!status?.capturing || !info.capture_supported}
              onChange={(target) => run("target", () => api.setCaptureTarget(target))}
            />
            <div className="row">
              {recording ? (
                <button className="btn destructive" disabled={pending === "rec"} onClick={() => run("rec", api.stopRecording)}>
                  <Square />
                  Stop recording
                </button>
              ) : (
                <button
                  className="btn"
                  disabled={pending === "rec" || uploadingTail || !info.capture_supported}
                  onClick={() => run("rec", api.startRecording)}
                >
                  <Circle />
                  Record
                </button>
              )}
              {live ? (
                <button className="btn destructive" disabled={pending === "live"} onClick={() => run("live", api.stopLive)}>
                  <Square />
                  Stop live
                </button>
              ) : (
                <button
                  className="btn"
                  disabled={pending === "live" || !info.capture_supported}
                  onClick={() => run("live", api.startLive)}
                >
                  <Radio />
                  Go live
                </button>
              )}
            </div>
          </div>
          <div className="stats" style={{ ["--cols" as string]: 4 }}>
            <Stat label="Segments recorded" value={rec ? rec.segments_recorded.toString() : "–"} />
            <Stat label="Segments uploaded" value={rec ? rec.segments_uploaded.toString() : "–"} />
            <Stat label="Frames dropped" value={rec ? rec.dropped_frames.toLocaleString() : "–"} />
            <Stat label="Live" value={live?.live ? `${live.width}×${live.height}` : "Off"} />
          </div>
          {rec?.last_error && <p className="error">{rec.last_error}</p>}
          {live?.last_error && <p className="error">{live.last_error}</p>}
        </Panel>
      </main>
    </div>
  );
}

function Panel(props: {
  title: string;
  channel?: string;
  meta?: ReactNode;
  action?: ReactNode;
  full?: boolean;
  children: ReactNode;
}) {
  return (
    <section className={`panel${props.full ? " full" : ""}`}>
      <div className="panel-head">
        <div className="row" style={{ gap: 0 }}>
          <h2>{props.title}</h2>
          {props.channel && <span className="channel">{props.channel}</span>}
        </div>
        <div className="row" style={{ gap: 14 }}>
          {props.meta}
          {props.action}
        </div>
      </div>
      <div className="panel-body">{props.children}</div>
    </section>
  );
}

function Stat({ label, value }: { label: string; value: string }) {
  return (
    <div className="stat">
      <span>{label}</span>
      <strong>{value}</strong>
    </div>
  );
}

function PortField({ port, onSave }: { port: number; onSave: (port: number) => void }) {
  const [value, setValue] = useState(String(port));
  useEffect(() => setValue(String(port)), [port]);
  const parsed = Number(value);
  const valid = Number.isInteger(parsed) && parsed >= 1024 && parsed <= 65535;
  return (
    <div className="row">
      <label className="muted" htmlFor="port">
        Listen on port
      </label>
      <input
        id="port"
        className="input port mono"
        inputMode="numeric"
        value={value}
        onChange={(e) => setValue(e.target.value.replace(/\D/g, ""))}
      />
      {parsed !== port && (
        <button className="btn" disabled={!valid} onClick={() => onSave(parsed)}>
          Save
        </button>
      )}
    </div>
  );
}

function CaptureChoice(props: {
  value: CaptureTarget;
  disabled: boolean;
  onChange: (target: CaptureTarget) => void;
}) {
  const options: { kind: CaptureTarget["kind"]; label: string }[] = [
    { kind: "game", label: "Game window" },
    { kind: "monitor", label: "Whole screen" },
  ];
  return (
    <div className="segmented" role="group" style={{ minWidth: 260 }}>
      {options.map((o) => (
        <button
          key={o.kind}
          type="button"
          aria-pressed={props.value.kind === o.kind}
          disabled={props.disabled}
          onClick={() => props.onChange({ kind: o.kind })}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

function telemetryTone(s: Status | null, streaming: boolean): { tone: Tone; children: string } {
  if (!streaming) return { tone: "idle", children: "Paused" };
  if (s?.telemetry?.receiving) return { tone: "good", children: "Receiving" };
  return { tone: "warning", children: "Waiting for F1 25" };
}

function uploadTone(s: Status | null): { tone: Tone; children: string } {
  switch (s?.upload?.state) {
    case "connected":
      return { tone: "good", children: "Connected" };
    case "connecting":
      return { tone: "busy", children: "Connecting" };
    case "reconnecting":
      return { tone: "serious", children: "Reconnecting" };
    case "refused":
      return { tone: "critical", children: "Key refused" };
    default:
      return { tone: "idle", children: "Stopped" };
  }
}

function videoTone(s: Status | null): { tone: Tone; children: string } {
  const rec = s?.recording;
  const live = s?.live;
  if (rec?.recording && live?.live) return { tone: "critical", children: "Recording and live" };
  if (rec?.recording) return { tone: "critical", children: "Recording" };
  if (live?.live) return { tone: "critical", children: "Live" };
  if (rec && !rec.finished && !rec.last_error) return { tone: "busy", children: "Uploading" };
  if (rec?.finished) return { tone: "good", children: "Uploaded" };
  return { tone: "idle", children: "Off" };
}
