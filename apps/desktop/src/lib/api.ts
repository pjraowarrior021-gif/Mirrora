// Typed wrapper around the MIRRORA Tauri command surface.
// Every function maps 1:1 to a `#[tauri::command]` in `src-tauri/src/commands.rs`.

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AppInfo,
  AppSettings,
  AuditEntry,
  Bootstrap,
  ClipboardEntry,
  DevAction,
  DevApproval,
  DevExecutionResult,
  Device,
  DeviceDiagnostics,
  DiscoveredPeer,
  HealthSnapshot,
  IdentityInfo,
  LatencyResult,
  LinkPairRequest,
  LinkStatus,
  LogcatResult,
  MdnsService,
  MirrorInfo,
  PairResult,
  PairingInfo,
  PrivacyStatus,
  RecordingInfo,
  RemoteListing,
  RestoreResult,
  ScreenshotResult,
  ScrcpyProfile,
  Session,
  Space,
  StartMirrorRequest,
  TransferRecord,
  TransferRequest,
  VaultEntry,
  Workflow,
  WorkflowRun,
} from "./types";

export function isTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export class MirroraError extends Error {
  code: string;
  constructor(code: string, message: string) {
    super(message);
    this.name = "MirroraError";
    this.code = code;
  }
}

export function parseError(err: unknown): MirroraError {
  if (err instanceof MirroraError) return err;
  const raw =
    typeof err === "string"
      ? err
      : err && typeof err === "object" && "message" in err
        ? String((err as { message: unknown }).message)
        : String(err);
  const idx = raw.indexOf("::");
  if (idx > 0) {
    return new MirroraError(raw.slice(0, idx), raw.slice(idx + 2));
  }
  return new MirroraError("error", raw || "An unknown error occurred.");
}

export function errorText(err: unknown): string {
  return parseError(err).message;
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const cleaned: Record<string, unknown> = {};
  if (args) {
    for (const [k, v] of Object.entries(args)) {
      if (v !== undefined) cleaned[k] = v;
    }
  }
  try {
    return await invoke<T>(cmd, cleaned);
  } catch (e) {
    throw parseError(e);
  }
}

export const api = {
  // ---- bootstrap / health / settings ----
  bootstrap: () => call<Bootstrap>("bootstrap"),
  healthSnapshot: () => call<HealthSnapshot>("health_snapshot"),
  getSettings: () => call<AppSettings>("get_settings"),
  updateSettings: (settings: AppSettings) => call<AppSettings>("update_settings", { settings }),

  // ---- security ----
  privacyStatus: () => call<PrivacyStatus>("privacy_status"),
  privacyLock: () => call<PrivacyStatus>("privacy_lock"),
  privacyUnlock: (pin?: string | null) => call<PrivacyStatus>("privacy_unlock", { pin: pin ?? null }),
  privacySetPin: (pin?: string | null) => call<PrivacyStatus>("privacy_set_pin", { pin: pin ?? null }),
  listAudit: (opts: { limit?: number; category?: string; severity?: string; query?: string } = {}) =>
    call<AuditEntry[]>("list_audit", {
      limit: opts.limit,
      category: opts.category || undefined,
      severity: opts.severity || undefined,
      query: opts.query || undefined,
    }),
  exportAudit: (path?: string | null) => call<string>("export_audit", { path: path ?? null }),
  clearAudit: () => call<void>("clear_audit"),

  // ---- devices & connectivity ----
  listDevices: () => call<Device[]>("list_devices"),
  refreshDevices: () => call<Device[]>("refresh_devices"),
  adbQrPairBegin: () =>
    call<{ serviceName: string; qrPayload: string; expiresAt: number; ttlSeconds: number }>("adb_qr_pair_begin"),
  adbQrPairCancel: () => call<void>("adb_qr_pair_cancel"),
  adbPair: (address: string, code: string) => call<string>("adb_pair", { address, code }),
  adbConnect: (address: string) => call<Device[]>("adb_connect", { address }),
  adbDisconnect: (address: string) => call<Device[]>("adb_disconnect", { address }),
  adbTcpip: (deviceId: string, port: number) => call<string>("adb_tcpip", { deviceId, port }),
  getMdnsServices: () => call<MdnsService[]>("get_mdns_services"),
  setPermission: (deviceId: string, permission: string, granted: boolean, durationMinutes?: number | null) =>
    call<Device>("set_permission", { deviceId, permission, granted, durationMinutes: durationMinutes ?? null }),
  renameDevice: (deviceId: string, alias: string | null) => call<Device>("rename_device", { deviceId, alias }),
  revokeDevice: (deviceId: string) => call<Device>("revoke_device", { deviceId }),
  restoreDevice: (deviceId: string) => call<Device[]>("restore_device", { deviceId }),
  removeDevice: (deviceId: string) => call<void>("remove_device", { deviceId }),

  // ---- mirror studio & spaces ----
  listProfiles: () => call<ScrcpyProfile[]>("list_profiles"),
  saveProfile: (profile: ScrcpyProfile) => call<ScrcpyProfile>("save_profile", { profile }),
  deleteProfile: (id: string) => call<void>("delete_profile", { id }),
  startMirror: (request: StartMirrorRequest) => call<MirrorInfo>("start_mirror", { request }),
  stopMirror: (sessionId: string) => call<void>("stop_mirror", { sessionId }),
  stopAllMirrors: () => call<void>("stop_all_mirrors"),
  listActiveMirrors: () => call<MirrorInfo[]>("list_active_mirrors"),
  takeScreenshot: (deviceId: string) => call<ScreenshotResult>("take_screenshot", { deviceId }),
  listRecordings: () => call<RecordingInfo[]>("list_recordings"),
  deleteRecording: (path: string) => call<void>("delete_recording", { path }),
  getRecordingsDir: () => call<string>("get_recordings_dir"),
  listSessions: (limit?: number) => call<Session[]>("list_sessions", { limit }),
  listSpaces: () => call<Space[]>("list_spaces"),
  saveSpace: (space: Space) => call<Space>("save_space", { space }),
  deleteSpace: (id: string) => call<void>("delete_space", { id }),
  restoreSpace: (id: string) => call<RestoreResult>("restore_space", { id }),

  // ---- file hub & vault ----
  listRemoteDir: (deviceId: string, path?: string | null) =>
    call<RemoteListing>("list_remote_dir", { deviceId, path: path ?? null }),
  enqueueTransfer: (request: TransferRequest) => call<TransferRecord>("enqueue_transfer", { request }),
  pauseTransfer: (id: string) => call<TransferRecord>("pause_transfer", { id }),
  resumeTransfer: (id: string) => call<TransferRecord>("resume_transfer", { id }),
  cancelTransfer: (id: string) => call<TransferRecord>("cancel_transfer", { id }),
  listTransfers: () => call<TransferRecord[]>("list_transfers"),
  getDownloadsDir: () => call<string>("get_downloads_dir"),
  vaultStore: (localPath: string) => call<VaultEntry>("vault_store", { localPath }),
  vaultList: () => call<VaultEntry[]>("vault_list"),
  vaultExtract: (id: string, destinationDir: string, overwrite?: boolean) =>
    call<string>("vault_extract", { id, destinationDir, overwrite: overwrite ?? false }),
  vaultDelete: (id: string) => call<void>("vault_delete", { id }),

  // ---- clipboard ----
  listClipboardHistory: () => call<ClipboardEntry[]>("list_clipboard_history"),
  saveLocalClipboard: (text: string) => call<ClipboardEntry>("save_local_clipboard", { text }),
  deleteClipboardEntry: (id: string) => call<void>("delete_clipboard_entry", { id }),
  clearClipboardHistory: () => call<void>("clear_clipboard_history"),
  getLastClipboard: () => call<string | null>("get_last_clipboard"),

  // ---- MIRRORA Link ----
  linkStatus: () => call<LinkStatus>("link_status"),
  linkStartServer: () => call<LinkStatus>("link_start_server"),
  linkStopServer: () => call<LinkStatus>("link_stop_server"),
  linkBeginPairing: (ttlSeconds?: number | null) => call<PairingInfo>("link_begin_pairing", { ttlSeconds: ttlSeconds ?? null }),
  linkCancelPairing: () => call<void>("link_cancel_pairing"),
  linkDiscover: () => call<DiscoveredPeer[]>("link_discover"),
  linkPair: (request: LinkPairRequest) => call<PairResult>("link_pair", { request }),
  linkSendClipboard: (sessionId: string, text: string) => call<ClipboardEntry>("link_send_clipboard", { sessionId, text }),
  linkCloseSession: (sessionId: string) => call<void>("link_close_session", { sessionId }),
  linkRespondApproval: (approvalId: string, approve: boolean) =>
    call<void>("link_respond_approval", { approvalId, approve }),
  linkRingDevice: (sessionId: string, action: "start" | "stop") =>
    call<void>("link_ring_device", { sessionId, action }),
  linkPanicLockAll: () => call<number>("link_panic_lock_all"),
  linkSendFile: (sessionId: string, localPath: string) =>
    call<string>("link_send_file", { sessionId, localPath }),

  // ---- TV Studio ----
  tvRemoteKey: (deviceId: string, keycode: number) => call<string>("tv_remote_key", { deviceId, keycode }),
  tvCastUrl: (deviceId: string, url: string, mime?: string | null) =>
    call<string>("tv_cast_url", { deviceId, url, mime: mime ?? null }),

  // ---- automation ----
  listWorkflows: () => call<Workflow[]>("list_workflows"),
  saveWorkflow: (workflow: Workflow) => call<Workflow>("save_workflow", { workflow }),
  deleteWorkflow: (id: string) => call<void>("delete_workflow", { id }),
  toggleWorkflow: (id: string, enabled: boolean) => call<Workflow>("toggle_workflow", { id, enabled }),
  runWorkflow: (id: string, deviceId?: string | null) => call<WorkflowRun>("run_workflow", { id, deviceId: deviceId ?? null }),
  listWorkflowRuns: (limit?: number) => call<WorkflowRun[]>("list_workflow_runs", { limit }),
  exportWorkflow: (id: string) => call<string>("export_workflow", { id }),
  importWorkflow: (json: string) => call<Workflow>("import_workflow", { json }),
  getWorkflowTemplates: () => call<Workflow[]>("get_workflow_templates"),

  // ---- developer console ----
  devListApps: (deviceId: string, includeSystem?: boolean) =>
    call<AppInfo[]>("dev_list_apps", { deviceId, includeSystem: includeSystem ?? false }),
  devRequestApproval: (deviceId: string, action: DevAction) =>
    call<DevApproval>("dev_request_approval", { deviceId, action }),
  devRespondApproval: (approvalId: string, approve: boolean) =>
    call<DevApproval>("dev_respond_approval", { approvalId, approve }),
  devExecute: (approvalId: string) => call<DevExecutionResult>("dev_execute", { approvalId }),
  devListApprovals: () => call<DevApproval[]>("dev_list_approvals"),
  devDeviceDiagnostics: (deviceId: string) => call<DeviceDiagnostics>("dev_device_diagnostics", { deviceId }),
  devMeasureLatency: (deviceId: string, samples?: number) =>
    call<LatencyResult>("dev_measure_latency", { deviceId, samples }),
  devExportReport: (deviceId: string, path?: string | null) =>
    call<string>("dev_export_report", { deviceId, path: path ?? null }),
  devLogcat: (deviceId: string, lines?: number, filter?: string | null) =>
    call<LogcatResult>("dev_logcat", { deviceId, lines, filter: filter || null }),
  devNetworkInfo: (deviceId: string) => call<Record<string, string>>("dev_network_info", { deviceId }),
  defaultSavePath: (kind: "audit" | "report" | "workflow", name?: string | null) =>
    call<string>("default_save_path", { kind, name: name ?? null }),
};

// ---- events ----

export interface AppEventMap {
  "adb-qr-status": { status: string; message: string; address: string | null };
  "device-updated": Device;
  "device-removed": string;
  "devices-snapshot": Device[];
  "session-updated": Session;
  "mirrors-changed": MirrorInfo[];
  "recordings-changed": null;
  "transfer-updated": TransferRecord;
  "audit": AuditEntry;
  "clipboard-updated": null;
  "clipboard-received": ClipboardEntry;
  "link-status": LinkStatus;
  "link-approval-request": import("./types").LinkApprovalInfo;
  "pairing-changed": null;
  "vault-changed": null;
  "workflows-changed": null;
  "automation-action": { page: string };
  "automation-toast": { title: string; message: string };
  "workflow-run": WorkflowRun;
  "dev-approval-request": DevApproval;
  "dev-approval-updated": { id: string; decision: string };
  "settings-updated": AppSettings;
  "privacy-changed": PrivacyStatus;
  "privacy-lock-engaged": null;
  "toast": { kind?: "info" | "success" | "warning" | "error"; title: string; message?: string };
}

export function onAppEvent<K extends keyof AppEventMap>(
  event: K,
  handler: (payload: AppEventMap[K]) => void,
): Promise<UnlistenFn> {
  return listen<AppEventMap[K]>(event, (e) => handler(e.payload));
}

export type { IdentityInfo };
