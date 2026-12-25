import { create } from "zustand";
import { api, errorText, isTauri, onAppEvent } from "@/lib/api";
import { isPageId, type PageId } from "@/lib/nav";
import type {
  AppSettings,
  AuditEntry,
  CapabilityMatrixRow,
  ClipboardEntry,
  DevApproval,
  Device,
  IdentityInfo,
  LinkStatus,
  MdnsService,
  MirrorInfo,
  PrivacyStatus,
  RecordingInfo,
  ScrcpyProfile,
  Session,
  Space,
  SupportStatus,
  Toast,
  ToolInfo,
  TransferRecord,
  VaultEntry,
  Workflow,
  WorkflowRun,
} from "@/lib/types";

const EMPTY_SETTINGS: AppSettings = {
  theme: "dark",
  minimizeToTray: false,
  autoReconnect: true,
  lowResourceMode: false,
  clipboardSyncEnabled: false,
  clipboardAutoApply: false,
  requireConnectionApproval: true,
  linkListenEnabled: false,
  dashboardLayout: [
    "quick-actions",
    "ecosystem",
    "devices",
    "active-work",
    "transfers",
    "automation",
    "activity",
  ],
  dashboardHidden: [],
  sidebarWidth: 248,
  defaultMirrorProfileId: "builtin-balanced",
  reduceMotion: false,
  filesDefaultRemotePath: "/sdcard",
  downloadsDir: null,
  deviceName: "MIRRORA Desktop",
  confirmDestructive: true,
  automationEnabled: true,
  auditRetentionDays: 30,
};

const EMPTY_PRIVACY: PrivacyStatus = {
  locked: false,
  lockedAt: null,
  pinSet: false,
  failedAttempts: 0,
  lockoutUntil: null,
};

const EMPTY_LINK: LinkStatus = {
  running: false,
  port: 0,
  discoveryActive: false,
  identityAvailable: false,
  identityError: null,
  deviceName: "",
  deviceId: "",
  fingerprint: "",
  hostAddresses: [],
  pairing: null,
  sessions: [],
  pendingApprovals: [],
};

let toastSeq = 0;
function nextToastId(): string {
  toastSeq += 1;
  return `toast-${Date.now().toString(36)}-${toastSeq}`;
}

function upsert<T>(list: T[], item: T, key: (x: T) => string, id: string, cap = 400): T[] {
  const next = [item, ...list.filter((x) => key(x) !== id)];
  return next.length > cap ? next.slice(0, cap) : next;
}

function applyTheme(settings: AppSettings): void {
  if (typeof document === "undefined") return;
  const root = document.documentElement;
  root.dataset.theme = settings.theme === "light" ? "light" : "dark";
  root.dataset.reduceMotion = settings.reduceMotion ? "true" : "false";
}

export interface AppStore {
  // lifecycle
  ready: boolean;
  booting: boolean;
  bootError: string | null;
  appName: string;
  version: string;
  platform: string;

  // domain
  devices: Device[];
  settings: AppSettings;
  identity: IdentityInfo | null;
  tools: ToolInfo[];
  connectionMatrix: CapabilityMatrixRow[];
  featureChecklist: Record<string, SupportStatus>;
  privacy: PrivacyStatus;
  link: LinkStatus;
  profiles: ScrcpyProfile[];
  mirrors: MirrorInfo[];
  sessions: Session[];
  transfers: TransferRecord[];
  clipboard: ClipboardEntry[];
  workflows: Workflow[];
  workflowRuns: WorkflowRun[];
  spaces: Space[];
  recordings: RecordingInfo[];
  vault: VaultEntry[];
  audit: AuditEntry[];
  devApprovals: DevApproval[];
  mdnsServices: MdnsService[];
  adbError: string | null;
  downloadsDir: string;
  dataDir: string;
  recordingsDir: string;
  localAddresses: string[];

  // UI state
  page: PageId;
  paletteOpen: boolean;
  toasts: Toast[];
  /** Id of a device whose detail sheet is open (rendered by App). */
  detailDeviceId: string | null;
  /** Incremented when the privacy lock engages, so transient UI can reset. */
  lockEpoch: number;

  // actions
  bootstrap: () => Promise<void>;
  setPage: (page: PageId) => void;
  setPaletteOpen: (open: boolean) => void;
  openDevice: (deviceId: string | null) => void;
  pushToast: (t: Omit<Toast, "id">) => void;
  dismissToast: (id: string) => void;
  updateSettings: (patch: Partial<AppSettings>) => Promise<void>;
  setDevices: (devices: Device[]) => void;
  setProfiles: (profiles: ScrcpyProfile[]) => void;
  setSpaces: (spaces: Space[]) => void;
  setClipboard: (clipboard: ClipboardEntry[]) => void;
  setVault: (vault: VaultEntry[]) => void;
  setRecordings: (recordings: RecordingInfo[]) => void;
  setWorkflows: (workflows: Workflow[]) => void;
  setWorkflowRuns: (runs: WorkflowRun[]) => void;
  setTransfers: (transfers: TransferRecord[]) => void;
  setAudit: (audit: AuditEntry[]) => void;
  setMdns: (services: MdnsService[]) => void;
  setLink: (link: LinkStatus) => void;
  setPrivacy: (privacy: PrivacyStatus) => void;
  setMirrors: (mirrors: MirrorInfo[]) => void;
  setSessions: (sessions: Session[]) => void;
  setDevApprovals: (approvals: DevApproval[]) => void;
}

let listenersAttached = false;
let attachPromise: Promise<void> | null = null;

async function attachListeners(): Promise<void> {
  if (listenersAttached) return;
  if (attachPromise) return attachPromise;
  attachPromise = (async () => {
    const set = useAppStore.setState;
    const get = useAppStore.getState;

    await onAppEvent("device-updated", (dev) => {
      set((s) => ({
        devices: s.devices.some((d) => d.id === dev.id)
          ? s.devices.map((d) => (d.id === dev.id ? dev : d))
          : [...s.devices, dev],
      }));
    });
    await onAppEvent("device-removed", (id) => {
      set((s) => ({ devices: s.devices.filter((d) => d.id !== id) }));
    });
    await onAppEvent("devices-snapshot", (devices) => set({ devices }));
    await onAppEvent("session-updated", (session) => {
      set((s) => ({ sessions: upsert(s.sessions, session, (x) => x.id, session.id, 200) }));
    });
    await onAppEvent("mirrors-changed", (mirrors) => set({ mirrors }));
    await onAppEvent("recordings-changed", () => {
      api
        .listRecordings()
        .then((recordings) => useAppStore.setState({ recordings }))
        .catch(() => undefined);
    });
    await onAppEvent("transfer-updated", (rec) => {
      set((s) => ({ transfers: upsert(s.transfers, rec, (x) => x.id, rec.id, 300) }));
    });
    await onAppEvent("audit", (entry) => {
      set((s) => ({ audit: upsert(s.audit, entry, (x) => x.id, entry.id, 500) }));
    });
    await onAppEvent("clipboard-updated", () => {
      api
        .listClipboardHistory()
        .then((clipboard) => useAppStore.setState({ clipboard }))
        .catch(() => undefined);
    });
    await onAppEvent("clipboard-received", () => {
      api
        .listClipboardHistory()
        .then((clipboard) => useAppStore.setState({ clipboard }))
        .catch(() => undefined);
    });
    await onAppEvent("link-status", (link) => {
      set((s) => ({
        link,
        devices: mergeLinkDevice(s.devices, link),
      }));
    });
    await onAppEvent("link-approval-request", (approval) => {
      set((s) => {
        const pending = s.link.pendingApprovals.some((a) => a.id === approval.id)
          ? s.link.pendingApprovals
          : [...s.link.pendingApprovals, approval];
        return { link: { ...s.link, pendingApprovals: pending } };
      });
      get().pushToast({
        kind: "warning",
        title: "Connection approval requested",
        message: `${approval.deviceName} wants to connect over MIRRORA Link. Review it in Connectivity.`,
      });
    });
    await onAppEvent("pairing-changed", () => {
      api
        .linkStatus()
        .then((link) => useAppStore.setState({ link }))
        .catch(() => undefined);
    });
    await onAppEvent("vault-changed", () => {
      api
        .vaultList()
        .then((vault) => useAppStore.setState({ vault }))
        .catch(() => undefined);
    });
    await onAppEvent("workflows-changed", () => {
      Promise.all([api.listWorkflows(), api.listWorkflowRuns(100)])
        .then(([workflows, workflowRuns]) => useAppStore.setState({ workflows, workflowRuns }))
        .catch(() => undefined);
    });
    await onAppEvent("automation-action", (payload) => {
      if (isPageId(payload.page)) get().setPage(payload.page);
    });
    await onAppEvent("automation-toast", (payload) => {
      get().pushToast({ kind: "info", title: payload.title, message: payload.message });
    });
    await onAppEvent("workflow-run", (run) => {
      set((s) => ({ workflowRuns: upsert(s.workflowRuns, run, (x) => x.id, run.id, 120) }));
    });
    await onAppEvent("dev-approval-request", (approval) => {
      set((s) => ({ devApprovals: upsert(s.devApprovals, approval, (x) => x.id, approval.id, 60) }));
      get().pushToast({
        kind: "warning",
        title: "Developer action needs approval",
        message: `${approval.summary} on ${approval.deviceName}.`,
      });
    });
    await onAppEvent("dev-approval-updated", (payload) => {
      set((s) => ({
        devApprovals: s.devApprovals.map((a) =>
          a.id === payload.id ? { ...a, decision: payload.decision } : a,
        ),
      }));
    });
    await onAppEvent("settings-updated", (settings) => {
      applyTheme(settings);
      set({ settings });
    });
    await onAppEvent("privacy-changed", (privacy) => {
      const wasLocked = useAppStore.getState().privacy.locked;
      set({ privacy });
      if (privacy.locked && !wasLocked) {
        set((s) => ({ paletteOpen: false, detailDeviceId: null, lockEpoch: s.lockEpoch + 1 }));
      }
    });
    await onAppEvent("privacy-lock-engaged", () => {
      set((s) => ({
        privacy: { ...s.privacy, locked: true },
        paletteOpen: false,
        detailDeviceId: null,
        lockEpoch: s.lockEpoch + 1,
      }));
    });
    await onAppEvent("toast", (t) => {
      get().pushToast({
        kind: t.kind ?? "info",
        title: t.title,
        message: t.message,
      });
    });
    listenersAttached = true;
  })();
  try {
    await attachPromise;
  } finally {
    attachPromise = null;
  }
}

/** Link sessions are also represented as devices; keep the device list in sync with link-status. */
function mergeLinkDevice(devices: Device[], link: LinkStatus): Device[] {
  const sessionPeerIds = new Set(link.sessions.map((s) => s.deviceId));
  let changed = false;
  const next = devices.map((d) => {
    if (d.transport !== "mirrora_link") return d;
    const connected = sessionPeerIds.has(d.id);
    if (connected && d.status !== "online") {
      changed = true;
      return { ...d, online: true, status: "online" as const };
    }
    if (!connected && d.online) {
      changed = true;
      return { ...d, online: false, status: "offline" as const };
    }
    return d;
  });
  return changed ? next : devices;
}

export const useAppStore = create<AppStore>((set, get) => ({
  ready: false,
  booting: false,
  bootError: null,
  appName: "MIRRORA",
  version: "",
  platform: "",

  devices: [],
  settings: EMPTY_SETTINGS,
  identity: null,
  tools: [],
  connectionMatrix: [],
  featureChecklist: {},
  privacy: EMPTY_PRIVACY,
  link: EMPTY_LINK,
  profiles: [],
  mirrors: [],
  sessions: [],
  transfers: [],
  clipboard: [],
  workflows: [],
  workflowRuns: [],
  spaces: [],
  recordings: [],
  vault: [],
  audit: [],
  devApprovals: [],
  mdnsServices: [],
  adbError: null,
  downloadsDir: "",
  dataDir: "",
  recordingsDir: "",
  localAddresses: [],

  page: "overview",
  paletteOpen: false,
  toasts: [],
  detailDeviceId: null,
  lockEpoch: 0,

  pushToast: (t) => {
    const toast: Toast = { ...t, id: nextToastId() };
    set((s) => ({ toasts: [...s.toasts.slice(-3), toast] }));
    if (typeof window !== "undefined") {
      window.setTimeout(() => {
        get().dismissToast(toast.id);
      }, t.kind === "error" ? 8000 : 5000);
    }
  },

  dismissToast: (id) => set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })),

  setPage: (page) => set({ page, paletteOpen: false }),

  setPaletteOpen: (open) => set({ paletteOpen: open }),

  openDevice: (deviceId) => set({ detailDeviceId: deviceId }),

  updateSettings: async (patch) => {
    const prev = get().settings;
    const optimistic = { ...prev, ...patch };
    applyTheme(optimistic);
    set({ settings: optimistic });
    try {
      const saved = await api.updateSettings(optimistic);
      applyTheme(saved);
      set({ settings: saved });
    } catch (err) {
      applyTheme(prev);
      set({ settings: prev });
      get().pushToast({ kind: "error", title: "Settings were not saved", message: errorText(err) });
    }
  },

  bootstrap: async () => {
    if (get().booting) return;
    if (!isTauri()) {
      set({
        bootError:
          "The MIRRORA backend is not reachable. Launch the desktop app (npm run tauri dev) to connect to your devices.",
        ready: false,
      });
      return;
    }
    set({ booting: true, bootError: null });
    try {
      await attachListeners();
      const b = await api.bootstrap();
      applyTheme(b.settings);
      set({
        ready: true,
        booting: false,
        appName: b.appName,
        version: b.version,
        platform: b.platform,
        devices: b.devices,
        settings: b.settings,
        identity: b.identity,
        tools: b.tools,
        connectionMatrix: b.connectionMatrix,
        featureChecklist: b.featureChecklist,
        privacy: b.privacy,
        link: b.link,
        profiles: b.profiles,
        mirrors: b.activeMirrors,
        sessions: b.sessions,
        transfers: b.transfers,
        clipboard: b.clipboard,
        workflows: b.workflows,
        workflowRuns: b.workflowRuns,
        spaces: b.spaces,
        recordings: b.recordings,
        vault: b.vault,
        audit: b.audit,
        devApprovals: b.devApprovals,
        mdnsServices: b.mdnsServices,
        adbError: b.adbError,
        downloadsDir: b.downloadsDir,
        dataDir: b.dataDir,
        recordingsDir: b.recordingsDir,
        localAddresses: b.localAddresses,
      });
    } catch (err) {
      set({ booting: false, bootError: errorText(err) });
    }
  },

  setDevices: (devices) => set({ devices }),
  setProfiles: (profiles) => set({ profiles }),
  setSpaces: (spaces) => set({ spaces }),
  setClipboard: (clipboard) => set({ clipboard }),
  setVault: (vault) => set({ vault }),
  setRecordings: (recordings) => set({ recordings }),
  setWorkflows: (workflows) => set({ workflows }),
  setWorkflowRuns: (workflowRuns) => set({ workflowRuns }),
  setTransfers: (transfers) => set({ transfers }),
  setAudit: (audit) => set({ audit }),
  setMdns: (mdnsServices) => set({ mdnsServices }),
  setLink: (link) => set((s) => ({ link, devices: mergeLinkDevice(s.devices, link) })),
  setPrivacy: (privacy) => set({ privacy }),
  setMirrors: (mirrors) => set({ mirrors }),
  setSessions: (sessions) => set({ sessions }),
  setDevApprovals: (devApprovals) => set({ devApprovals }),
}));

export function resetStoreForTests(): void {
  listenersAttached = false;
  attachPromise = null;
  useAppStore.setState({
    ready: false,
    booting: false,
    bootError: null,
    devices: [],
    settings: EMPTY_SETTINGS,
    identity: null,
    tools: [],
    connectionMatrix: [],
    featureChecklist: {},
    privacy: EMPTY_PRIVACY,
    link: EMPTY_LINK,
    profiles: [],
    mirrors: [],
    sessions: [],
    transfers: [],
    clipboard: [],
    workflows: [],
    workflowRuns: [],
    spaces: [],
    recordings: [],
    vault: [],
    audit: [],
    devApprovals: [],
    mdnsServices: [],
    adbError: null,
    page: "overview",
    paletteOpen: false,
    toasts: [],
    detailDeviceId: null,
    lockEpoch: 0,
  });
}
