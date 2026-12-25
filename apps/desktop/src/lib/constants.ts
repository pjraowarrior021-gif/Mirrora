// Display metadata for domain enums and fixed option sets. Kept free of React so it can be
// unit-tested and reused by non-UI helpers.

import type { DeviceKind, PermissionId, SupportStatus, Transport } from "./types";

export interface PermissionMeta {
  id: PermissionId;
  label: string;
  description: string;
  /** Sensitive permissions get an extra confirmation before they are granted. */
  sensitive: boolean;
}

export const PERMISSIONS: PermissionMeta[] = [
  {
    id: "screen_view",
    label: "Screen viewing",
    description: "Allow live screen mirroring and screenshots from this device.",
    sensitive: true,
  },
  {
    id: "remote_input",
    label: "Remote input",
    description: "Allow key events, TV remote keys and developer actions on this device.",
    sensitive: true,
  },
  {
    id: "file_access",
    label: "File access",
    description: "Allow browsing device storage and uploading or downloading files.",
    sensitive: true,
  },
  {
    id: "clipboard",
    label: "Clipboard",
    description: "Allow this device to exchange clipboard text with MIRRORA.",
    sensitive: true,
  },
  {
    id: "audio",
    label: "Audio",
    description: "Allow audio forwarding in mirror sessions with audio enabled.",
    sensitive: true,
  },
  {
    id: "camera",
    label: "Camera",
    description: "Reserved for camera-related capabilities. No current transport uses it.",
    sensitive: true,
  },
  {
    id: "notifications",
    label: "Notifications",
    description: "Allow MIRRORA to surface this device's notifications when supported.",
    sensitive: false,
  },
  {
    id: "persistent_session",
    label: "Persistent session",
    description: "Allow this device to reconnect automatically without asking again.",
    sensitive: true,
  },
];

const PERMISSION_MAP = new Map<string, PermissionMeta>(PERMISSIONS.map((p) => [p.id, p]));

export function permissionMeta(id: string): PermissionMeta {
  return (
    PERMISSION_MAP.get(id) ?? {
      id: id as PermissionId,
      label: id.replace(/_/g, " "),
      description: "Unknown permission.",
      sensitive: true,
    }
  );
}

export const PERMISSION_DURATIONS: { label: string; minutes: number | null }[] = [
  { label: "Until revoked", minutes: null },
  { label: "1 hour", minutes: 60 },
  { label: "8 hours", minutes: 480 },
  { label: "24 hours", minutes: 1440 },
  { label: "7 days", minutes: 10080 },
];

export const DEVICE_KINDS: Record<DeviceKind, string> = {
  android_phone: "Android phone",
  android_tablet: "Android tablet",
  android_tv: "Android TV",
  windows_pc: "Windows PC",
  other_mirrora: "MIRRORA peer",
  unknown: "Unknown device",
};

export const TRANSPORTS: Record<Transport, string> = {
  adb_usb: "ADB · USB",
  adb_wifi: "ADB · Wi-Fi",
  mirrora_link: "MIRRORA Link",
  google_cast: "Google Cast",
  dlna: "DLNA",
  miracast: "Miracast",
  ethernet: "Ethernet",
  webrtc: "WebRTC",
  unknown: "Unknown transport",
};

export function deviceKindLabel(kind: string): string {
  return DEVICE_KINDS[kind as DeviceKind] ?? kind;
}

export function transportLabel(transport: string): string {
  return TRANSPORTS[transport as Transport] ?? transport;
}

export interface SupportMeta {
  label: string;
  tone: "success" | "info" | "warning" | "primary" | "muted";
  description: string;
}

export const SUPPORT_META: Record<SupportStatus, SupportMeta> = {
  supported: {
    label: "Supported",
    tone: "success",
    description: "Implemented and exercised end to end on supported transports.",
  },
  partial: {
    label: "Partial",
    tone: "info",
    description: "Works, with limits that are called out in the interface.",
  },
  experimental: {
    label: "Experimental",
    tone: "warning",
    description: "Available behind explicit opt-in and may change or fail.",
  },
  planned: {
    label: "Planned",
    tone: "primary",
    description: "Designed and tracked, but not available in this build.",
  },
  unsupported: {
    label: "Unsupported",
    tone: "muted",
    description: "Not offered by this build or the underlying transport.",
  },
};

export function supportMeta(status: string): SupportMeta {
  return SUPPORT_META[status as SupportStatus] ?? SUPPORT_META.unsupported;
}

/** Human labels for every key in `feature_checklist()` emitted by the Rust core. */
export const FEATURE_LABELS: Record<string, string> = {
  // mirroring
  "mirror.usb": "USB screen mirroring (scrcpy)",
  "mirror.wireless_adb": "Wireless ADB mirroring (scrcpy)",
  "mirror.input": "Mirror keyboard & mouse control",
  "mirror.audio": "Mirror audio forwarding",
  "mirror.clipboard_autosync": "scrcpy clipboard autosync (gated)",
  "mirror.screenshot": "Screenshots",
  "mirror.recording": "Session recording (MP4 / MKV)",
  "mirror.virtual_display": "Virtual display (--new-display)",
  "mirror.gamepad": "Gamepad forwarding",
  // planned media & streaming
  pc_to_phone_stream: "PC screen → phone streaming",
  phone_to_pc_camera: "Phone camera → PC streaming",
  notification_sync: "Notification sync",
  // files & clipboard
  files_adb: "ADB file browser & verified transfers",
  files_directory_transfer: "Whole-folder transfer (recursive)",
  vault_aes_gcm: "Encrypted vault (AES-256-GCM)",
  clipboard_link: "Clipboard exchange over MIRRORA Link",
  clipboard_adb: "Clipboard over ADB",
  // TV & casting
  tv_adb_remote: "Android TV remote (ADB key events)",
  tv_cast_discovery: "Cast device discovery (mDNS)",
  tv_cast_streaming: "Google Cast streaming",
  dlna: "DLNA media sharing",
  miracast: "Miracast",
  webrtc: "WebRTC transport",
  // platform
  automation: "Local automation engine",
  developer_console: "Developer console (approval-gated)",
  link_pairing: "MIRRORA Link pairing",
  link_server: "MIRRORA Link listener",
  nearby_discovery: "Nearby device discovery (UDP)",
  encrypted_transport: "TLS 1.3 encrypted transport",
  android_companion: "Android companion app",
  signed_release: "Signed Windows installer",
};

export function featureLabel(key: string): string {
  return (
    FEATURE_LABELS[key] ??
    key
      .split(/[._]/)
      .filter(Boolean)
      .map((w) => w.charAt(0).toUpperCase() + w.slice(1))
      .join(" ")
  );
}

export interface TvKey {
  keycode: number;
  label: string;
  icon:
    | "power"
    | "home"
    | "back"
    | "menu"
    | "up"
    | "down"
    | "left"
    | "right"
    | "ok"
    | "volume_up"
    | "volume_down"
    | "mute"
    | "channel_up"
    | "channel_down"
    | "play_pause"
    | "play"
    | "pause"
    | "stop"
    | "prev"
    | "next"
    | "rewind"
    | "fast_forward"
    | "info"
    | "input";
}

/** The exact keycode set accepted by `tv_remote_key` in the Rust backend. */
export const TV_KEYS: TvKey[] = [
  { keycode: 26, label: "Power", icon: "power" },
  { keycode: 3, label: "Home", icon: "home" },
  { keycode: 4, label: "Back", icon: "back" },
  { keycode: 82, label: "Menu", icon: "menu" },
  { keycode: 19, label: "Up", icon: "up" },
  { keycode: 20, label: "Down", icon: "down" },
  { keycode: 21, label: "Left", icon: "left" },
  { keycode: 22, label: "Right", icon: "right" },
  { keycode: 23, label: "OK", icon: "ok" },
  { keycode: 24, label: "Volume up", icon: "volume_up" },
  { keycode: 25, label: "Volume down", icon: "volume_down" },
  { keycode: 164, label: "Mute", icon: "mute" },
  { keycode: 166, label: "Channel up", icon: "channel_up" },
  { keycode: 167, label: "Channel down", icon: "channel_down" },
  { keycode: 85, label: "Play / Pause", icon: "play_pause" },
  { keycode: 126, label: "Play", icon: "play" },
  { keycode: 127, label: "Pause", icon: "pause" },
  { keycode: 86, label: "Stop", icon: "stop" },
  { keycode: 88, label: "Previous", icon: "prev" },
  { keycode: 87, label: "Next", icon: "next" },
  { keycode: 89, label: "Rewind", icon: "rewind" },
  { keycode: 90, label: "Fast forward", icon: "fast_forward" },
  { keycode: 165, label: "Info", icon: "info" },
  { keycode: 178, label: "TV input", icon: "input" },
];

/** Default dashboard widgets; mirrors `AppSettings::default()` in the Rust backend. */
export const DEFAULT_DASHBOARD_WIDGETS = [
  "quick-actions",
  "ecosystem",
  "devices",
  "active-work",
  "transfers",
  "automation",
  "activity",
] as const;

export type DashboardWidgetId = (typeof DEFAULT_DASHBOARD_WIDGETS)[number];

export const DASHBOARD_WIDGETS: Record<DashboardWidgetId, { label: string; description: string }> = {
  "quick-actions": { label: "Quick actions", description: "One-click entry points for common tasks" },
  ecosystem: { label: "Ecosystem status", description: "Connected identity, transport and listener summary" },
  devices: { label: "Devices", description: "Live device cards with battery and trust state" },
  "active-work": { label: "Active work", description: "Running mirrors, link sessions and approvals" },
  transfers: { label: "Transfers", description: "Files moving to and from your devices" },
  automation: { label: "Automation", description: "Workflow status and recent runs" },
  activity: { label: "Activity", description: "Recent security and system audit entries" },
};

export const WORKFLOW_PAGES: { id: string; label: string }[] = [
  { id: "overview", label: "Overview" },
  { id: "devices", label: "Devices" },
  { id: "connectivity", label: "Connectivity" },
  { id: "mirror", label: "Mirror Studio" },
  { id: "multi", label: "Multi-Screen Studio" },
  { id: "tv", label: "TV Studio" },
  { id: "files", label: "File Hub" },
  { id: "clipboard", label: "Universal Clipboard" },
  { id: "audio", label: "Audio Studio" },
  { id: "recording", label: "Recording Studio" },
  { id: "automation", label: "Automation Studio" },
  { id: "developer", label: "Developer Console" },
  { id: "security", label: "Security Center" },
  { id: "settings", label: "Settings" },
];

export const ALERT_TONE_CLASS: Record<string, string> = {
  info: "border-info/30 bg-info-soft text-info",
  success: "border-success/30 bg-success-soft text-success",
  warning: "border-warning/30 bg-warning-soft text-warning",
  danger: "border-danger/30 bg-danger-soft text-danger",
  primary: "border-primary/30 bg-primary-soft text-primary-strong",
  muted: "border-line bg-surface-2 text-fg-muted",
};
