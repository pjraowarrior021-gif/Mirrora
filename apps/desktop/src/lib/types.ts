// TypeScript mirror of the MIRRORA Rust domain models. Field names follow the serde
// representation used across the Tauri IPC boundary (camelCase, snake_case enum tags).

export type SupportStatus = "supported" | "partial" | "experimental" | "planned" | "unsupported";

export type PermissionId =
  | "screen_view"
  | "remote_input"
  | "file_access"
  | "clipboard"
  | "audio"
  | "camera"
  | "notifications"
  | "persistent_session";

export type DeviceKind =
  | "android_phone"
  | "android_tablet"
  | "android_tv"
  | "windows_pc"
  | "other_mirrora"
  | "unknown";

export type Transport =
  | "adb_usb"
  | "adb_wifi"
  | "mirrora_link"
  | "google_cast"
  | "dlna"
  | "miracast"
  | "ethernet"
  | "webrtc"
  | "unknown";

export type DeviceStatus = "online" | "offline" | "unauthorized" | "connecting";
export type TrustState = "discovered" | "trusted" | "revoked";

export interface PermissionGrant {
  permission: PermissionId;
  grantedAt: number;
  expiresAt: number | null;
}

export interface FeatureCapability {
  id: string;
  label: string;
  status: SupportStatus;
  detail: string;
}

export interface BatteryInfo {
  level: number | null;
  charging: boolean;
  status: string;
  temperatureC: number | null;
}

export interface ScreenInfo {
  width: number;
  height: number;
  densityDpi: number;
}

export interface StorageInfo {
  totalBytes: number;
  availableBytes: number;
}

export interface Device {
  id: string;
  name: string;
  alias: string | null;
  kind: DeviceKind;
  transport: Transport;
  serial: string | null;
  address: string | null;
  online: boolean;
  status: DeviceStatus;
  trust: TrustState;
  trustBasis: string;
  fingerprint: string | null;
  model: string | null;
  manufacturer: string | null;
  androidVersion: string | null;
  sdk: number | null;
  abi: string | null;
  battery: BatteryInfo | null;
  screen: ScreenInfo | null;
  storage: StorageInfo | null;
  permissions: PermissionGrant[];
  clipboardSync: boolean;
  autoReconnect: boolean;
  defaultProfileId: string | null;
  adbRoundTripMs: number | null;
  lastSeenAt: number | null;
  firstSeenAt: number;
  updatedAt: number;
  lastError: string | null;
  capabilities: FeatureCapability[];
}

export interface Session {
  id: string;
  deviceId: string;
  deviceName: string;
  kind: string;
  transport: string;
  status: string;
  startedAt: number;
  endedAt: number | null;
  detail: string;
}

export interface AuditEntry {
  id: string;
  ts: number;
  category: string;
  severity: "info" | "warning" | "critical" | string;
  actor: string;
  action: string;
  detail: string;
}

export interface ToolInfo {
  name: string;
  purpose: string;
  path: string | null;
  version: string | null;
  available: boolean;
  license: string;
  note: string;
}

export interface IdentityInfo {
  deviceId: string;
  name: string;
  fingerprint: string;
  algorithm: string;
  storage: string;
  createdAt: number;
}

export interface CapabilityMatrixRow {
  combination: string;
  primary: string;
  adapter: string;
  status: SupportStatus;
  note: string;
}

export interface AppSettings {
  theme: "dark" | "light";
  minimizeToTray: boolean;
  autoReconnect: boolean;
  lowResourceMode: boolean;
  clipboardSyncEnabled: boolean;
  clipboardAutoApply: boolean;
  requireConnectionApproval: boolean;
  linkListenEnabled: boolean;
  dashboardLayout: string[];
  dashboardHidden: string[];
  sidebarWidth: number;
  defaultMirrorProfileId: string;
  reduceMotion: boolean;
  filesDefaultRemotePath: string;
  downloadsDir: string | null;
  deviceName: string;
  confirmDestructive: boolean;
  automationEnabled: boolean;
  auditRetentionDays: number;
}

// ---------- Mirroring ----------

export interface ScrcpyOptions {
  maxSize: number | null;
  maxFps: number | null;
  videoBitRate: number | null;
  videoCodec: string | null;
  audio: boolean;
  audioBitRate: number | null;
  audioCodec: string | null;
  audioSource: string | null;
  control: boolean;
  clipboardAutosync: boolean;
  stayAwake: boolean;
  turnScreenOff: boolean;
  alwaysOnTop: boolean;
  borderless: boolean;
  windowTitle: string | null;
  windowWidth: number | null;
  windowHeight: number | null;
  windowX: number | null;
  windowY: number | null;
  crop: string | null;
  newDisplay: string | null;
  startApp: string | null;
  recordPath: string | null;
  recordFormat: string | null;
  timeLimitS: number | null;
  noWindow: boolean;
}

export interface ScrcpyProfile {
  id: string;
  name: string;
  description: string;
  builtIn: boolean;
  options: ScrcpyOptions;
  createdAt: number;
  updatedAt: number;
}

export interface MirrorInfo {
  id: string;
  deviceId: string;
  deviceName: string;
  serial: string;
  pid: number;
  startedAt: number;
  recording: boolean;
  recordPath: string | null;
  recordFormat: string | null;
  profileName: string;
  noWindow: boolean;
  windowTitle: string;
  audio: boolean;
  control: boolean;
  experimentalVirtualDisplay: boolean;
  notes: string[];
}

export interface RecordingRequest {
  fileName?: string | null;
  format?: "mp4" | "mkv" | string | null;
  noWindow?: boolean | null;
  timeLimitS?: number | null;
}

export interface StartMirrorRequest {
  deviceId: string;
  profileId?: string | null;
  options?: ScrcpyOptions | null;
  origin?: string | null;
  record?: RecordingRequest | null;
}

export interface ScreenshotResult {
  path: string;
  dataUrl: string;
  width: number | null;
  height: number | null;
}

export interface RecordingInfo {
  name: string;
  path: string;
  sizeBytes: number;
  modifiedAt: number;
  format: string;
}

export interface Space {
  id: string;
  name: string;
  description: string;
  deviceIds: string[];
  layout: "grid" | "horizontal" | "vertical" | string;
  columns: number;
  profileId: string | null;
  createdAt: number;
  updatedAt: number;
}

export interface RestoreResult {
  started: MirrorInfo[];
  errors: string[];
}

// ---------- Files ----------

export interface RemoteEntry {
  name: string;
  isDir: boolean;
  isSymlink: boolean;
  size: number;
  modifiedEpochS: number | null;
}

export interface RemoteListing {
  path: string;
  entries: RemoteEntry[];
}

export type TransferDirection = "upload" | "download";
/** Mirrors the backend check in `files::enqueue_transfer`: ask | overwrite | keep_both. */
export type ConflictPolicy = "ask" | "overwrite" | "keep_both";

export interface TransferRequest {
  deviceId: string;
  direction: TransferDirection;
  localPath: string;
  remotePath: string;
  conflictPolicy?: ConflictPolicy | null;
}

export interface TransferRecord {
  id: string;
  deviceId: string;
  deviceName: string;
  serial: string;
  direction: TransferDirection;
  localPath: string;
  remotePath: string;
  totalBytes: number;
  transferredBytes: number;
  status: "queued" | "active" | "paused" | "completed" | "failed" | "cancelled" | "duplicate" | string;
  sha256Local: string | null;
  sha256Remote: string | null;
  verified: boolean | null;
  error: string | null;
  speedBps: number | null;
  createdAt: number;
  updatedAt: number;
  completedAt: number | null;
}

export interface VaultEntry {
  id: string;
  originalName: string;
  storedName: string;
  plaintextBytes: number;
  storedBytes: number;
  sha256: string;
  chunkCount: number;
  createdAt: number;
  localSourcePath: string | null;
}

// ---------- Clipboard ----------

export interface ClipboardEntry {
  id: string;
  ts: number;
  direction: "sent" | "received" | "local" | string;
  source: string;
  deviceId: string | null;
  deviceName: string | null;
  text: string;
  mime: string;
  applied: boolean;
}

// ---------- Link ----------

export interface PairingInfo {
  code: string;
  uri: string;
  host: string;
  port: number;
  fingerprint: string;
  deviceName: string;
  expiresAt: number;
  ttlSeconds: number;
}

export interface LinkSessionInfo {
  id: string;
  deviceId: string;
  deviceName: string;
  fingerprint: string;
  platform: string;
  establishedAt: number;
  direction: "incoming" | "outgoing" | string;
}

export interface LinkApprovalInfo {
  id: string;
  deviceId: string;
  deviceName: string;
  fingerprint: string;
  platform: string;
  requestedAt: number;
  expiresAt: number;
}

export interface LinkStatus {
  running: boolean;
  port: number;
  discoveryActive: boolean;
  identityAvailable: boolean;
  identityError: string | null;
  deviceName: string;
  deviceId: string;
  fingerprint: string;
  hostAddresses: string[];
  pairing: PairingInfo | null;
  sessions: LinkSessionInfo[];
  pendingApprovals: LinkApprovalInfo[];
}

export interface LinkPairRequest {
  uri?: string | null;
  host?: string | null;
  port?: number | null;
  code?: string | null;
  expectedFingerprint?: string | null;
}

export interface PairResult {
  device: Device;
  sessionId: string;
}

export interface DiscoveredPeer {
  deviceId: string;
  name: string;
  platform: string;
  kind: string;
  port: number;
  fingerprint: string;
  address: string;
}

// ---------- Security & health ----------

export interface PrivacyStatus {
  locked: boolean;
  lockedAt: number | null;
  pinSet: boolean;
  failedAttempts: number;
  lockoutUntil: number | null;
}

export interface HealthSnapshot {
  version: string;
  os: string;
  uptimeMs: number;
  dataDir: string;
  recordingsDir: string;
  dbBytes: number;
  auditCount: number;
  deviceCount: number;
  workflowCount: number;
  activeMirrors: number;
  activeTransfers: number;
  linkRunning: boolean;
  privacyLocked: boolean;
  identityAvailable: boolean;
  memoryTotalMb: number | null;
  memoryAvailableMb: number | null;
  lowResourceMode: boolean;
  tools: ToolInfo[];
  features: Record<string, SupportStatus>;
}

// ---------- Automation ----------

export type EventKind =
  | "manual"
  | "device_connected"
  | "trusted_device_connected"
  | "clipboard_received"
  | "transfer_completed";

export type Trigger =
  | { type: "manual" }
  | { type: "device_connected"; deviceId?: string | null }
  | { type: "trusted_device_connected"; deviceId?: string | null }
  | { type: "clipboard_received"; deviceId?: string | null }
  | { type: "transfer_completed"; deviceId?: string | null };

export type Condition =
  | { type: "device_trusted" }
  | { type: "device_online" }
  | { type: "device_android" }
  | { type: "permission_granted"; permission: PermissionId }
  | { type: "device_is_kind"; kind: DeviceKind };

export type Action =
  | { type: "open_page"; page: string }
  | { type: "apply_profile"; profileId: string; deviceId?: string | null }
  | { type: "enable_clipboard_sync"; deviceId?: string | null }
  | { type: "disable_clipboard_sync"; deviceId?: string | null }
  | { type: "start_mirror"; profileId?: string | null; deviceId?: string | null }
  | { type: "stop_mirror"; deviceId?: string | null }
  | { type: "notify"; title: string; message: string };

export interface Workflow {
  id: string;
  name: string;
  description: string;
  enabled: boolean;
  trigger: Trigger;
  conditions: Condition[];
  actions: Action[];
  createdAt: number;
  updatedAt: number;
}

export interface WorkflowStep {
  action: string;
  status: string;
  detail: string;
  at: number;
}

export interface WorkflowRun {
  id: string;
  workflowId: string;
  workflowName: string;
  trigger: string;
  status: string;
  startedAt: number;
  finishedAt: number | null;
  deviceId: string | null;
  steps: WorkflowStep[];
  error: string | null;
}

// ---------- Developer Console ----------

export type DevAction =
  | { type: "keyevent"; keycode: number }
  | { type: "launch_app"; package: string }
  | { type: "force_stop"; package: string }
  | { type: "uninstall"; package: string }
  | { type: "install_apk"; localPath: string }
  | { type: "open_url"; url: string; mime?: string | null };

export interface DevApproval {
  id: string;
  deviceId: string;
  deviceName: string;
  action: DevAction;
  risk: "low" | "moderate" | "high" | "destructive" | string;
  summary: string;
  detail: string;
  createdAt: number;
  expiresAt: number;
  decision: "pending" | "approved" | "denied" | "expired" | "used" | "failed" | string;
}

export interface DevExecutionResult {
  approvalId: string;
  summary: string;
  output: string;
  executedAt: number;
}

export interface LatencyResult {
  samplesMs: number[];
  minMs: number;
  avgMs: number;
  maxMs: number;
  note: string;
}

export interface LogcatResult {
  text: string;
  lineLimit: number;
  filter: string | null;
}

export interface DeviceDiagnostics {
  generatedAt: number;
  device: Device;
  network: Record<string, string>;
  note: string;
}

export interface AppInfo {
  package: string;
  apkPath: string | null;
  isSystem: boolean;
}

export interface MdnsService {
  serviceName: string;
  serviceType: string;
  address: string;
  connectable: boolean;
}

// ---------- Bootstrap ----------

export interface Bootstrap {
  appName: string;
  version: string;
  platform: string;
  devices: Device[];
  settings: AppSettings;
  identity: IdentityInfo;
  tools: ToolInfo[];
  connectionMatrix: CapabilityMatrixRow[];
  featureChecklist: Record<string, SupportStatus>;
  privacy: PrivacyStatus;
  link: LinkStatus;
  profiles: ScrcpyProfile[];
  activeMirrors: MirrorInfo[];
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
}

// ---------- UI-only helpers ----------

export interface Toast {
  id: string;
  kind: "info" | "success" | "warning" | "error";
  title: string;
  message?: string;
}
