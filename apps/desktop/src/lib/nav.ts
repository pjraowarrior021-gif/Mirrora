import type { LucideIcon } from "lucide-react";
import {
  AppWindow,
  AudioLines,
  ClipboardList,
  Disc3,
  FolderOpen,
  LayoutDashboard,
  MonitorPlay,
  Settings,
  ShieldCheck,
  Smartphone,
  Terminal,
  Tv,
  Workflow,
  Wifi,
} from "lucide-react";

export const PAGE_IDS = [
  "overview",
  "devices",
  "connectivity",
  "mirror",
  "multi",
  "tv",
  "files",
  "clipboard",
  "audio",
  "recording",
  "automation",
  "developer",
  "security",
  "settings",
] as const;

export type PageId = (typeof PAGE_IDS)[number];

export type PageGroup = "Workspace" | "Mirror & Media" | "Flow" | "System";

export interface PageMeta {
  id: PageId;
  label: string;
  /** Short label used in dense surfaces such as the command palette. */
  description: string;
  group: PageGroup;
  icon: LucideIcon;
  keywords: string[];
  /** Requires the app to be unlocked (privacy lock). */
  sensitive?: boolean;
}

export const PAGES: PageMeta[] = [
  {
    id: "overview",
    label: "Overview",
    description: "Ecosystem health, quick actions and live activity across your devices.",
    group: "Workspace",
    icon: LayoutDashboard,
    keywords: ["home", "dashboard", "status", "summary"],
  },
  {
    id: "devices",
    label: "Devices",
    description: "Every known device, its identity, trust state and per-device permissions.",
    group: "Workspace",
    icon: Smartphone,
    keywords: ["phone", "tablet", "trust", "permissions", "revoke", "rename"],
  },
  {
    id: "connectivity",
    label: "Connectivity",
    description: "ADB over USB or Wi-Fi, mDNS discovery and the MIRRORA Link listener.",
    group: "Workspace",
    icon: Wifi,
    keywords: ["adb", "wifi", "tcpip", "mdns", "link", "pairing", "qr", "tls", "network"],
    sensitive: true,
  },
  {
    id: "mirror",
    label: "Mirror Studio",
    description: "Launch supervised scrcpy sessions with explicit quality profiles.",
    group: "Mirror & Media",
    icon: MonitorPlay,
    keywords: ["scrcpy", "mirror", "screen", "profile", "screenshot", "bitrate"],
    sensitive: true,
  },
  {
    id: "multi",
    label: "Multi-Screen Studio",
    description: "Save device spaces and restore several mirror sessions together.",
    group: "Mirror & Media",
    icon: AppWindow,
    keywords: ["spaces", "grid", "layout", "multiple", "restore"],
    sensitive: true,
  },
  {
    id: "tv",
    label: "TV Studio",
    description: "D-pad remote, media transport keys and URL hand-off for Android TV.",
    group: "Mirror & Media",
    icon: Tv,
    keywords: ["android tv", "remote", "cast", "dpad", "media", "keycode"],
    sensitive: true,
  },
  {
    id: "audio",
    label: "Audio Studio",
    description: "Audio-aware mirror profiles and an honest view of audio routing support.",
    group: "Mirror & Media",
    icon: AudioLines,
    keywords: ["sound", "speaker", "microphone", "bitrate", "codec"],
    sensitive: true,
  },
  {
    id: "recording",
    label: "Recording Studio",
    description: "Record mirror sessions to MP4 or MKV and manage local captures.",
    group: "Mirror & Media",
    icon: Disc3,
    keywords: ["capture", "video", "mp4", "mkv", "screenshots"],
    sensitive: true,
  },
  {
    id: "files",
    label: "File Hub",
    description: "Browse device storage, run verified transfers and use the encrypted vault.",
    group: "Flow",
    icon: FolderOpen,
    keywords: ["transfer", "upload", "download", "sdcard", "vault", "encrypt", "sha256"],
    sensitive: true,
  },
  {
    id: "clipboard",
    label: "Universal Clipboard",
    description: "Shared clipboard history across paired devices with explicit apply controls.",
    group: "Flow",
    icon: ClipboardList,
    keywords: ["copy", "paste", "text", "history", "sync"],
    sensitive: true,
  },
  {
    id: "automation",
    label: "Automation Studio",
    description: "Local event-driven workflows: triggers, conditions and actions.",
    group: "Flow",
    icon: Workflow,
    keywords: ["workflow", "trigger", "rule", "routine", "template"],
    sensitive: true,
  },
  {
    id: "developer",
    label: "Developer Console",
    description: "Approval-gated device actions, diagnostics, latency and logcat.",
    group: "System",
    icon: Terminal,
    keywords: ["adb", "logcat", "latency", "apps", "apk", "keyevent", "diagnostics"],
    sensitive: true,
  },
  {
    id: "security",
    label: "Security Center",
    description: "Privacy lock, audit trail, identities, revocation and the support matrix.",
    group: "System",
    icon: ShieldCheck,
    keywords: ["privacy", "lock", "pin", "audit", "trust", "matrix", "capabilities", "health"],
    sensitive: false,
  },
  {
    id: "settings",
    label: "Settings",
    description: "Appearance, behaviour, clipboard defaults, dashboard layout and data.",
    group: "System",
    icon: Settings,
    keywords: ["theme", "tray", "layout", "downloads", "preferences", "about"],
  },
];

export const PAGE_GROUPS: PageGroup[] = ["Workspace", "Mirror & Media", "Flow", "System"];

const PAGE_MAP = new Map<string, PageMeta>(PAGES.map((p) => [p.id, p]));

export function isPageId(value: string): value is PageId {
  return PAGE_MAP.has(value);
}

export function pageMeta(id: PageId): PageMeta {
  return PAGE_MAP.get(id) ?? PAGES[0];
}

/** Ctrl/Cmd+1…9 and Ctrl/Cmd+0 map onto the first ten pages in navigation order. */
export const SHORTCUT_PAGES: PageId[] = [
  "overview",
  "devices",
  "connectivity",
  "mirror",
  "multi",
  "tv",
  "files",
  "clipboard",
  "audio",
  "recording",
];
