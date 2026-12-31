import { invoke } from "@tauri-apps/api/core";

export type Server = "staging" | "local";
export type CaptureTarget = { kind: "game" } | { kind: "monitor" };

export interface Prefs {
  server: Server;
  org_id: string | null;
  vehicle_id: string | null;
  scope: Scope | null;
  device_id: string | null;
  hardware_id: string | null;
  udp_port: number;
  capture_target: CaptureTarget;
  video: VideoSettings;
}

export type Tier = "standard" | "high" | "max";

export interface Quality {
  height: number;
  fps: number;
  tier: Tier;
}

export interface VideoSettings {
  record: Quality;
  live: Quality;
}

export interface Scope {
  org_name: string;
  org_slug: string;
  vehicle_name: string;
  vehicle_slug: string;
}

export interface AppInfo {
  version: string;
  server: Server;
  signed_in: boolean;
  prefs: Prefs;
  hardware_id: string;
  computer_name: string;
  has_key: boolean;
  capture_supported: boolean;
}

export interface Profile {
  entity_id: string;
  first_name: string | null;
  last_name: string | null;
}

export interface Org {
  id: string;
  slug: string;
  name: string;
}

export interface Vehicle {
  id: string;
  slug: string;
  name: string;
}

export interface Device {
  id: string;
  name: string;
  hardware_id: string | null;
}

export interface TelemetryStatus {
  listening: boolean;
  port: number;
  receiving: boolean;
  packets: number;
  readings: number;
  rejected_packets: number;
  packet_format: number | null;
  last_packet_at: string | null;
  last_error: string | null;
}

export type LinkState = "connecting" | "connected" | "reconnecting" | "refused" | "stopped";

export interface UploadStatus {
  state: LinkState;
  queued: number;
  sent: number;
  dropped: number;
  rejected: number;
  last_error: string | null;
}

export interface RecordingStatus {
  recording: boolean;
  encoder: string | null;
  width: number;
  height: number;
  fps: number;
  bitrate: number;
  stalled: boolean;
  segments_recorded: number;
  segments_uploaded: number;
  video_id: string | null;
  finished: boolean;
  last_error: string | null;
}

export interface LiveStatus {
  live: boolean;
  width: number;
  height: number;
  fps: number;
  bitrate: number;
  stalled: boolean;
  last_error: string | null;
}

export interface Status {
  telemetry: TelemetryStatus | null;
  upload: UploadStatus | null;
  recording: RecordingStatus | null;
  live: LiveStatus | null;
  capturing: boolean;
}

export const api = {
  appInfo: () => invoke<AppInfo>("app_info"),
  signIn: (server: Server, email: string, password: string) =>
    invoke<Profile>("sign_in", { server, email, password }),
  signOut: () => invoke<void>("sign_out"),
  me: () => invoke<Profile>("me"),
  orgs: () => invoke<Org[]>("list_orgs"),
  vehicles: (org: string) => invoke<Vehicle[]>("list_vehicles", { org }),
  canManageDevices: (org: string) => invoke<boolean>("can_manage_devices", { org }),
  setUpDevice: (org: string, vehicle: string) => invoke<Device>("set_up_device", { org, vehicle }),
  startStreaming: () => invoke<void>("start_streaming"),
  stopStreaming: () => invoke<void>("stop_streaming"),
  setUdpPort: (port: number) => invoke<Prefs>("set_udp_port", { port }),
  setCaptureTarget: (target: CaptureTarget) => invoke<Prefs>("set_capture_target", { target }),
  setVideoSettings: (video: VideoSettings) => invoke<Prefs>("set_video_settings", { video }),
  startRecording: () => invoke<void>("start_recording"),
  stopRecording: () => invoke<void>("stop_recording"),
  startLive: () => invoke<void>("start_live"),
  stopLive: () => invoke<void>("stop_live"),
  status: () => invoke<Status>("status"),
};

export function message(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : "Something went wrong.";
}

export const serverLabel: Record<Server, string> = {
  staging: "Staging",
  local: "Local",
};

export const appUrl: Record<Server, string> = {
  staging: "https://mapache-staging.racing",
  local: "http://localhost:10310",
};
