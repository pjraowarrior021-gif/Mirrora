import * as React from "react";
import {
  CircleCheck,
  Clapperboard,
  Clock,
  Film,
  FolderOpen,
  HardDrive,
  MonitorPlay,
  Play,
  RefreshCw,
  Square,
  Timer,
  Trash,
  TriangleExclamationPoint,
  Volume2,
  VolumeX,
} from "lucide-react";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { api, errorText } from "@/lib/api";
import { useAppStore } from "@/store/app";
import { PageBody, PageHeader } from "@/components/layout/PageHeader";
import { Button } from "@/components/ui/button";
import {
  Alert,
  Badge,
  Card,
  CardHeader,
  EmptyState,
  Field,
  HonestNote,
  Input,
  Select,
  Stat,
  StatusDot,
  ToggleRow,
} from "@/components/ui/primitives";
import { ConfirmDialog } from "@/components/ui/dialog";
import { DeviceSelect, deviceLabel } from "@/components/DeviceSelect";
import { formatBytes, formatDateTime, formatDuration, sanitizeFileName } from "@/lib/format";
import { useNow } from "@/lib/hooks";
import { refreshMirrors } from "@/lib/actions";
import type { Device, RecordingInfo, ScrcpyOptions } from "@/lib/types";

function hasPermission(device: Device, permission: string): boolean {
  const grant = device.permissions.find((p) => p.permission === permission);
  if (!grant) return false;
  return grant.expiresAt === null || grant.expiresAt > Date.now();
}

function canRecord(d: Device): boolean {
  return d.online && d.status === "online" && d.trust === "trusted" && d.kind.startsWith("android") && hasPermission(d, "screen_view");
}

const FALLBACK_OPTIONS: ScrcpyOptions = {
  maxSize: 1600,
  maxFps: 60,
  videoBitRate: 8_000_000,
  videoCodec: null,
  audio: true,
  audioBitRate: 128_000,
  audioCodec: "opus",
  audioSource: null,
  control: true,
  clipboardAutosync: true,
  stayAwake: true,
  turnScreenOff: false,
  alwaysOnTop: false,
  borderless: false,
  windowTitle: null,
  windowWidth: null,
  windowHeight: null,
  windowX: null,
  windowY: null,
  crop: null,
  newDisplay: null,
  startApp: null,
  recordPath: null,
  recordFormat: null,
  timeLimitS: null,
  noWindow: false,
};

export default function RecordingStudioPage() {
  const devices = useAppStore((s) => s.devices);
  const profiles = useAppStore((s) => s.profiles);
  const mirrors = useAppStore((s) => s.mirrors);
  const recordings = useAppStore((s) => s.recordings);
  const setRecordings = useAppStore((s) => s.setRecordings);
  const recordingsDir = useAppStore((s) => s.recordingsDir);
  const settings = useAppStore((s) => s.settings);
  const openDevice = useAppStore((s) => s.openDevice);
  const pushToast = useAppStore((s) => s.pushToast);
  const now = useNow(1000);

  const ready = React.useMemo(() => devices.filter(canRecord), [devices]);
  const gated = React.useMemo(
    () => devices.filter((d) => d.online && d.trust === "trusted" && d.kind.startsWith("android") && !hasPermission(d, "screen_view")),
    [devices],
  );
  const recordingSessions = mirrors.filter((m) => m.recording);

  const [deviceId, setDeviceId] = React.useState("");
  const [profileId, setProfileId] = React.useState(settings.defaultMirrorProfileId || "builtin-balanced");
  const [fileName, setFileName] = React.useState("");
  const [format, setFormat] = React.useState<"mp4" | "mkv">("mp4");
  const [showWindow, setShowWindow] = React.useState(true);
  const [limitEnabled, setLimitEnabled] = React.useState(false);
  const [limitSeconds, setLimitSeconds] = React.useState("300");
  const [captureAudio, setCaptureAudio] = React.useState(true);
  const [starting, setStarting] = React.useState(false);
  const [stoppingId, setStoppingId] = React.useState<string | null>(null);
  const [deleting, setDeleting] = React.useState<RecordingInfo | null>(null);
  const [refreshing, setRefreshing] = React.useState(false);
  const [formError, setFormError] = React.useState<string | null>(null);

  React.useEffect(() => {
    if (deviceId && ready.some((d) => d.id === deviceId)) return;
    setDeviceId(ready[0]?.id ?? "");
  }, [ready, deviceId]);

  React.useEffect(() => {
    if (profiles.length > 0 && !profiles.some((p) => p.id === profileId)) {
      const fallback = profiles.find((p) => p.id === settings.defaultMirrorProfileId) ?? profiles[0];
      if (fallback) setProfileId(fallback.id);
    }
  }, [profiles, profileId, settings.defaultMirrorProfileId]);

  const device = devices.find((d) => d.id === deviceId) ?? null;
  const profile = profiles.find((p) => p.id === profileId) ?? null;
  const audioAllowed = device ? hasPermission(device, "audio") : false;
  const headless = !showWindow;
  const parsedLimit = limitEnabled || headless ? Number(limitSeconds) : NaN;
  const limitValid = Number.isFinite(parsedLimit) && parsedLimit >= 1 && parsedLimit <= 86_400;

  const refreshRecordings = async () => {
    setRefreshing(true);
    try {
      const [list, active] = await Promise.all([api.listRecordings(), api.listActiveMirrors()]);
      setRecordings(list);
      useAppStore.setState({ mirrors: active });
    } catch (err) {
      pushToast({ kind: "error", title: "Could not refresh recordings", message: errorText(err) });
    } finally {
      setRefreshing(false);
    }
  };

  const startRecording = async () => {
    if (!device) return;
    setFormError(null);
    if ((limitEnabled || headless) && !limitValid) {
      setFormError("Enter a duration limit between 1 second and 24 hours. A headless recording needs a limit so it cannot run invisibly forever.");
      return;
    }
    setStarting(true);
    try {
      const base = profile?.options ?? FALLBACK_OPTIONS;
      const cleanName = fileName.trim() ? sanitizeFileName(fileName.trim()) : null;
      const options: ScrcpyOptions = {
        ...base,
        audio: captureAudio && audioAllowed,
        recordPath: null,
        recordFormat: null,
        noWindow: headless,
        timeLimitS: limitEnabled || headless ? Math.round(parsedLimit) : null,
      };
      const info = await api.startMirror({
        deviceId: device.id,
        profileId: null,
        options,
        origin: "recording",
        record: {
          fileName: cleanName,
          format,
          noWindow: headless,
          timeLimitS: limitEnabled || headless ? Math.round(parsedLimit) : null,
        },
      });
      await refreshMirrors();
      pushToast({
        kind: "success",
        title: "Recording started",
        message: `${deviceLabel(device)} → ${info.recordPath ?? "recordings folder"}${headless ? ` · stops after ${Math.round(parsedLimit)}s` : ""}`,
      });
    } catch (err) {
      const msg = errorText(err);
      setFormError(msg);
      pushToast({ kind: "error", title: "Recording could not start", message: msg });
    } finally {
      setStarting(false);
    }
  };

  const stopSession = async (id: string) => {
    setStoppingId(id);
    try {
      await api.stopMirror(id);
      const [list, active] = await Promise.all([api.listRecordings(), api.listActiveMirrors()]);
      setRecordings(list);
      useAppStore.setState({ mirrors: active });
      pushToast({ kind: "success", title: "Recording finalized", message: "scrcpy closed the file. It should now appear in the library below." });
    } catch (err) {
      pushToast({ kind: "error", title: "Could not stop recording", message: errorText(err) });
    } finally {
      setStoppingId(null);
    }
  };

  const removeRecording = async () => {
    if (!deleting) return;
    try {
      await api.deleteRecording(deleting.path);
      const list = await api.listRecordings();
      setRecordings(list);
      pushToast({ kind: "info", title: "Recording deleted", message: deleting.name });
      setDeleting(null);
    } catch (err) {
      pushToast({ kind: "error", title: "Could not delete recording", message: errorText(err) });
      setDeleting(null);
    }
  };

  const reveal = async (path: string) => {
    try {
      await revealItemInDir(path);
    } catch (err) {
      pushToast({ kind: "error", title: "Could not open the folder", message: errorText(err) });
    }
  };

  const totalBytes = recordings.reduce((sum, r) => sum + r.sizeBytes, 0);

  return (
    <PageBody>
      <PageHeader
        icon={Clapperboard}
        title="Recording Studio"
        description="Record a device screen with scrcpy into MIRRORA's managed recordings folder. Sessions stay supervised, files are written only there, and every recording start and stop is audited."
        actions={
          <>
            <Button variant="secondary" size="sm" loading={refreshing} onClick={() => void refreshRecordings()}>
              <RefreshCw />
              Refresh
            </Button>
            <Button
              variant="secondary"
              size="sm"
              disabled={!recordingsDir}
              title={recordingsDir ? `Open ${recordingsDir}` : "Recordings folder is unavailable"}
              onClick={() => void reveal(recordingsDir)}
            >
              <FolderOpen />
              Recordings folder
            </Button>
          </>
        }
      />

      <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
        <Stat icon={Film} label="Recordings saved" value={recordings.length} hint="MP4 and MKV files in the managed folder" />
        <Stat icon={HardDrive} label="Disk used" value={formatBytes(totalBytes)} hint={recordingsDir || "Recordings folder"} />
        <Stat icon={CircleCheck} label="Recording now" value={recordingSessions.length} hint={recordingSessions.length ? "Stop a session to finalize its file" : "No recording sessions active"} tone={recordingSessions.length ? "danger" : "default"} />
        <Stat icon={MonitorPlay} label="Ready devices" value={ready.length} hint="Online, trusted, Screen viewing granted" tone={ready.length ? "primary" : "default"} />
      </div>

      {recordingSessions.length > 0 ? (
        <Card className="flex flex-col gap-3 p-4 sm:p-5">
          <CardHeader
            icon={Clapperboard}
            title="Recording sessions in progress"
            description="Files are finalized when the scrcpy process exits. Stopping a session ends the recording cleanly."
            action={<Badge tone="danger"><StatusDot tone="danger" pulse className="size-1.5" /> {recordingSessions.length} recording</Badge>}
          />
          <div className="flex flex-col gap-2.5">
            {recordingSessions.map((m) => (
              <div key={m.id} className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-line bg-surface-2/50 p-3.5">
                <div className="min-w-0">
                  <div className="flex flex-wrap items-center gap-2">
                    <StatusDot tone="danger" pulse />
                    <p className="text-[13.5px] font-bold text-fg">{m.deviceName}</p>
                    <Badge tone="neutral">{m.profileName}</Badge>
                    <Badge tone="neutral">{(m.recordFormat ?? "mp4").toUpperCase()}</Badge>
                    <Badge tone={m.audio ? "success" : "muted"}>
                      {m.audio ? <Volume2 /> : <VolumeX />}
                      {m.audio ? "Audio" : "No audio"}
                    </Badge>
                  </div>
                  <p className="mt-1 text-xs text-fg-muted">
                    Elapsed {formatDuration(now - m.startedAt)} · started {formatDateTime(m.startedAt)} · PID {m.pid}
                  </p>
                  {m.recordPath ? <p className="mt-1 break-all font-mono text-[11px] text-fg-subtle">{m.recordPath}</p> : null}
                  {!m.noWindow ? (
                    <p className="mt-1 text-[11.5px] text-fg-subtle">
                      Close the mirror window to stop, or use the Stop button here so MIRRORA can refresh the library.
                    </p>
                  ) : null}
                </div>
                <Button size="sm" variant="danger-soft" loading={stoppingId === m.id} onClick={() => void stopSession(m.id)}>
                  <Square />
                  Stop recording
                </Button>
              </div>
            ))}
          </div>
        </Card>
      ) : null}

      <div className="grid gap-4 xl:grid-cols-[minmax(0,1.05fr)_minmax(0,0.95fr)]">
        <Card className="flex flex-col gap-4 p-4 sm:p-5">
          <CardHeader
            icon={Clapperboard}
            title="New recording"
            description="Launch scrcpy with recording enabled. The destination is always inside MIRRORA's recordings folder; the file name is sanitized."
          />
          {ready.length === 0 ? (
            <EmptyState
              icon={Clapperboard}
              title="No device is ready to record"
              description="Recording needs an online, trusted Android device with Screen viewing permission. Connect one in Connectivity and grant access from its device panel."
              action={
                <Button variant="secondary" size="sm" disabled={gated.length === 0} onClick={() => gated[0] && openDevice(gated[0].id)}>
                  <MonitorPlay />
                  Review {gated[0] ? deviceLabel(gated[0]) : "device"}
                </Button>
              }
            />
          ) : (
            <>
              {formError ? (
                <Alert tone="danger" icon={TriangleExclamationPoint} title="Recording was not started">
                  {formError}
                </Alert>
              ) : null}
              <div className="grid gap-3 sm:grid-cols-2">
                <Field label="Device" hint={device?.model ? `${device.manufacturer ?? ""} ${device.model}`.trim() : undefined}>
                  <DeviceSelect devices={ready} value={deviceId} onChange={setDeviceId} />
                </Field>
                <Field label="Mirror profile" hint={profile?.description}>
                  <Select value={profileId} onChange={(e) => setProfileId(e.target.value)}>
                    {profiles.length === 0 ? <option value="builtin-balanced">Balanced (built-in)</option> : null}
                    {profiles.map((p) => (
                      <option key={p.id} value={p.id}>
                        {p.name}
                        {p.builtIn ? " · built-in" : " · custom"}
                      </option>
                    ))}
                  </Select>
                </Field>
                <Field label="File name" hint="Optional. Leave blank for Device-YYYYMMDD-HHMMSS. Extension is chosen by the format below.">
                  <Input
                    value={fileName}
                    maxLength={60}
                    placeholder="e.g. demo-walkthrough"
                    onChange={(e) => setFileName(e.target.value)}
                  />
                </Field>
                <Field label="Container format" hint="MP4 plays in most players; MKV survives a sudden power loss better.">
                  <Select value={format} onChange={(e) => setFormat(e.target.value === "mkv" ? "mkv" : "mp4")}>
                    <option value="mp4">MP4</option>
                    <option value="mkv">MKV (Matroska)</option>
                  </Select>
                </Field>
              </div>

              <div className="grid gap-2 sm:grid-cols-2">
                <ToggleRow
                  title="Show the mirror window"
                  description="Turn off for a headless recording. Headless recordings require a duration limit."
                  checked={showWindow}
                  onCheckedChange={setShowWindow}
                />
                <ToggleRow
                  title="Capture device audio"
                  description={
                    audioAllowed
                      ? "Uses the Audio permission; the profile's audio bitrate and codec apply."
                      : "Audio permission is not granted for this device, so the recording will be silent."
                  }
                  checked={captureAudio && audioAllowed}
                  disabled={!audioAllowed}
                  onCheckedChange={setCaptureAudio}
                />
                <ToggleRow
                  title="Stop automatically after a time limit"
                  description="scrcpy exits and finalizes the file when the limit is reached."
                  checked={limitEnabled || headless}
                  disabled={headless}
                  onCheckedChange={setLimitEnabled}
                />
                <Field
                  label="Time limit (seconds)"
                  hint={headless ? "Required for headless recording; 1–86400." : "1–86400 seconds. Leave the toggle off for an open-ended recording."}
                  error={(limitEnabled || headless) && !limitValid ? "Enter a whole number between 1 and 86400." : undefined}
                >
                  <div className="relative">
                    <Input
                      type="number"
                      min={1}
                      max={86_400}
                      step={1}
                      disabled={!limitEnabled && !headless}
                      value={limitSeconds}
                      onChange={(e) => setLimitSeconds(e.target.value)}
                    />
                    <Timer className="pointer-events-none absolute right-3 top-1/2 size-4 -translate-y-1/2 text-fg-subtle" />
                  </div>
                </Field>
              </div>

              {headless && !limitValid ? (
                <Alert tone="warning" icon={Timer} title="Headless recordings must have a time limit">
                  Without a window there is nothing to close, so MIRRORA refuses to start an open-ended headless recording. Set a limit
                  above or turn the mirror window back on.
                </Alert>
              ) : null}

              <div className="flex flex-wrap items-center gap-2">
                <Button
                  variant="primary"
                  loading={starting}
                  disabled={!device || ((limitEnabled || headless) && !limitValid)}
                  onClick={() => void startRecording()}
                >
                  <Play />
                  Start recording
                </Button>
                <span className="text-[11.5px] text-fg-subtle">
                  {showWindow ? "A scrcpy mirror window opens; recording stops when it closes." : "No window opens; scrcpy records headlessly."}
                </span>
              </div>
            </>
          )}
          <HonestNote>
            Recording captures the device’s video stream (and audio when enabled). scrcpy writes the file directly; MIRRORA deletes only MP4
            and MKV files that live inside its recordings folder.
          </HonestNote>
        </Card>

        <Card className="flex flex-col gap-3 p-4 sm:p-5">
          <CardHeader
            icon={Film}
            title="Recording library"
            description={recordingsDir ? `Folder: ${recordingsDir}` : "Managed recordings folder"}
            action={<Badge tone="neutral">{recordings.length} files</Badge>}
          />
          {recordings.length === 0 ? (
            <EmptyState
              compact
              icon={Film}
              title="No recordings yet"
              description="Start a recording on the left. Files appear here as soon as scrcpy finalizes them."
            />
          ) : (
            <div className="flex flex-col gap-2.5">
              {recordings.map((r) => (
                <div key={r.path} className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-line bg-surface-2/50 p-3">
                  <div className="flex min-w-0 items-center gap-3">
                    <span className="grid size-9 shrink-0 place-items-center rounded-xl border border-line bg-surface text-primary-strong">
                      <Film className="size-4" />
                    </span>
                    <div className="min-w-0">
                      <p className="truncate text-[13px] font-bold text-fg">{r.name}</p>
                      <p className="mt-0.5 flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[11.5px] text-fg-muted">
                        <span>{formatBytes(r.sizeBytes)}</span>
                        <span className="text-fg-subtle">·</span>
                        <span className="inline-flex items-center gap-1"><Clock className="size-3" /> {formatDateTime(r.modifiedAt)}</span>
                        <span className="text-fg-subtle">·</span>
                        <Badge tone={r.format === "mkv" ? "info" : "primary"}>{r.format.toUpperCase()}</Badge>
                      </p>
                    </div>
                  </div>
                  <div className="flex items-center gap-1.5">
                    <Button size="xs" variant="secondary" onClick={() => void reveal(r.path)}>
                      <FolderOpen />
                      Reveal
                    </Button>
                    <Button size="icon-xs" variant="ghost" aria-label={`Delete ${r.name}`} title="Delete recording" onClick={() => setDeleting(r)}>
                      <Trash />
                    </Button>
                  </div>
                </div>
              ))}
            </div>
          )}
          <HonestNote>
            MIRRORA cannot play recordings itself; use “Reveal” to open the file in your default player. Only files inside this folder are
            listed and deletable from here.
          </HonestNote>
        </Card>
      </div>

      <ConfirmDialog
        open={!!deleting}
        onClose={() => setDeleting(null)}
        onConfirm={() => void removeRecording()}
        title={`Delete “${deleting?.name ?? ""}”?`}
        description="The recording file is permanently removed from the recordings folder. This cannot be undone."
        confirmLabel="Delete recording"
        tone="danger"
        icon={<Trash className="size-4" />}
      >
        {deleting ? (
          <p className="text-xs leading-relaxed text-fg-muted">
            {formatBytes(deleting.sizeBytes)} · recorded {formatDateTime(deleting.modifiedAt)}
          </p>
        ) : null}
      </ConfirmDialog>
    </PageBody>
  );
}
