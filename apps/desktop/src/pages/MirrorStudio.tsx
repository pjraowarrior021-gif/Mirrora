import * as React from "react";
import {
  Camera,
  CircleCheck,
  Copy,
  FolderOpen,
  MonitorPlay,
  Pencil,
  Plus,
  RotateCcw,
  Save,
  SlidersHorizontal,
  Smartphone,
  Sparkles,
  Square,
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
  CopyButton,
  EmptyState,
  Field,
  HonestNote,
  Input,
  Select,
  Separator,
  Stat,
  StatusDot,
  ToggleRow,
} from "@/components/ui/primitives";
import { ConfirmDialog, Dialog } from "@/components/ui/dialog";
import { DeviceSelect, deviceLabel } from "@/components/DeviceSelect";
import { formatDateTime } from "@/lib/format";
import { useNow } from "@/lib/hooks";
import { refreshMirrors } from "@/lib/actions";
import type { Device, MirrorInfo, ScrcpyOptions, ScrcpyProfile, ScreenshotResult } from "@/lib/types";

/* ------------------------------------------------------------- helpers */

const DEFAULT_OPTIONS: ScrcpyOptions = {
  maxSize: null,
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

function hasPermission(device: Device, permission: string): boolean {
  const grant = device.permissions.find((p) => p.permission === permission);
  if (!grant) return false;
  return grant.expiresAt === null || grant.expiresAt > Date.now();
}

function canMirror(d: Device): boolean {
  return d.online && d.status === "online" && d.trust === "trusted" && d.kind.startsWith("android") && hasPermission(d, "screen_view");
}

function mbps(bps: number | null): string {
  if (bps === null) return "auto";
  const v = bps / 1_000_000;
  return `${v >= 10 ? v.toFixed(0) : v.toFixed(1)} Mbps`;
}

function kbps(bps: number | null): string {
  if (bps === null) return "auto";
  return `${Math.round(bps / 1000)} kbps`;
}

function summarizeOptions(o: ScrcpyOptions): string[] {
  const parts: string[] = [];
  parts.push(o.maxSize ? `${o.maxSize}px max` : "Native resolution");
  if (o.maxFps) parts.push(`${o.maxFps} fps`);
  parts.push(mbps(o.videoBitRate));
  parts.push(o.audio ? `Audio · ${kbps(o.audioBitRate)}` : "No audio");
  parts.push(o.control ? "Input enabled" : "View only");
  if (o.clipboardAutosync) parts.push("Clipboard autosync");
  if (o.stayAwake) parts.push("Stay awake");
  if (o.turnScreenOff) parts.push("Screen off");
  if (o.alwaysOnTop) parts.push("Always on top");
  if (o.borderless) parts.push("Borderless");
  if (o.newDisplay) parts.push("Experimental virtual display");
  return parts;
}

function NumberField({
  label,
  hint,
  value,
  onChange,
  placeholder,
  min,
  max,
  step,
  suffix,
}: {
  label: string;
  hint?: string;
  value: number | null;
  onChange: (next: number | null) => void;
  placeholder?: string;
  min?: number;
  max?: number;
  step?: number;
  suffix?: string;
}) {
  const [text, setText] = React.useState(value === null ? "" : String(value));
  React.useEffect(() => {
    setText(value === null ? "" : String(value));
  }, [value]);
  return (
    <Field label={label} hint={hint}>
      <div className="relative">
        <Input
          type="number"
          inputMode="decimal"
          min={min}
          max={max}
          step={step}
          placeholder={placeholder}
          value={text}
          onChange={(e) => {
            const raw = e.target.value;
            setText(raw);
            if (raw.trim() === "") {
              onChange(null);
              return;
            }
            const n = Number(raw);
            onChange(Number.isFinite(n) ? n : null);
          }}
        />
        {suffix ? (
          <span className="pointer-events-none absolute right-3 top-1/2 -translate-y-1/2 text-[11px] font-semibold text-fg-subtle">
            {suffix}
          </span>
        ) : null}
      </div>
    </Field>
  );
}

/* ------------------------------------------------------------------ page */

export default function MirrorStudioPage() {
  const devices = useAppStore((s) => s.devices);
  const profiles = useAppStore((s) => s.profiles);
  const setProfiles = useAppStore((s) => s.setProfiles);
  const mirrors = useAppStore((s) => s.mirrors);
  const setMirrors = useAppStore((s) => s.setMirrors);
  const settings = useAppStore((s) => s.settings);
  const updateSettings = useAppStore((s) => s.updateSettings);
  const openDevice = useAppStore((s) => s.openDevice);
  const pushToast = useAppStore((s) => s.pushToast);
  const now = useNow(30_000);

  const readyDevices = React.useMemo(() => devices.filter(canMirror), [devices]);
  const gatedDevices = React.useMemo(
    () =>
      devices.filter(
        (d) => d.online && d.status === "online" && d.trust === "trusted" && d.kind.startsWith("android") && !hasPermission(d, "screen_view"),
      ),
    [devices],
  );

  const [selectedDevice, setSelectedDevice] = React.useState("");
  const [selectedProfile, setSelectedProfile] = React.useState(settings.defaultMirrorProfileId || "builtin-balanced");
  const [starting, setStarting] = React.useState(false);
  const [useOverrides, setUseOverrides] = React.useState(false);
  const [overrides, setOverrides] = React.useState({
    audio: true,
    control: true,
    clipboardAutosync: true,
    stayAwake: true,
    alwaysOnTop: false,
    borderless: false,
    turnScreenOff: false,
  });
  const [stoppingId, setStoppingId] = React.useState<string | null>(null);
  const [shotBusyId, setShotBusyId] = React.useState<string | null>(null);
  const [shot, setShot] = React.useState<ScreenshotResult | null>(null);
  const [shotFor, setShotFor] = React.useState<string>("");

  // editor / confirm state
  const [editor, setEditor] = React.useState<{ profile: ScrcpyProfile; isNew: boolean } | null>(null);
  const [savingProfile, setSavingProfile] = React.useState(false);
  const [profileError, setProfileError] = React.useState<string | null>(null);
  const [deleting, setDeleting] = React.useState<ScrcpyProfile | null>(null);
  const [confirmStopAll, setConfirmStopAll] = React.useState(false);
  const [refreshing, setRefreshing] = React.useState(false);

  React.useEffect(() => {
    if (selectedDevice && readyDevices.some((d) => d.id === selectedDevice)) return;
    setSelectedDevice(readyDevices[0]?.id ?? "");
  }, [readyDevices, selectedDevice]);

  React.useEffect(() => {
    if (profiles.length > 0 && !profiles.some((p) => p.id === selectedProfile)) {
      const fallback = profiles.find((p) => p.id === settings.defaultMirrorProfileId) ?? profiles[0];
      if (fallback) setSelectedProfile(fallback.id);
    }
  }, [profiles, selectedProfile, settings.defaultMirrorProfileId]);

  const activeProfile = profiles.find((p) => p.id === selectedProfile) ?? null;
  const selectedDeviceObj = devices.find((d) => d.id === selectedDevice) ?? null;

  const doRefresh = async () => {
    setRefreshing(true);
    try {
      const [list, profs] = await Promise.all([api.listActiveMirrors(), api.listProfiles()]);
      setMirrors(list);
      setProfiles(profs);
    } catch (err) {
      pushToast({ kind: "error", title: "Could not refresh mirrors", message: errorText(err) });
    } finally {
      setRefreshing(false);
    }
  };

  const startMirror = async () => {
    if (!selectedDeviceObj) return;
    setStarting(true);
    try {
      let options: ScrcpyOptions | null = null;
      if (useOverrides && activeProfile) {
        options = { ...activeProfile.options, ...overrides };
      }
      const info = await api.startMirror({
        deviceId: selectedDeviceObj.id,
        profileId: useOverrides ? null : selectedProfile || null,
        options,
        origin: "mirror",
      });
      await refreshMirrors();
      pushToast({
        kind: "success",
        title: "Mirror session started",
        message: `${info.windowTitle}${info.notes.length ? ` · ${info.notes[0]}` : ""}`,
      });
    } catch (err) {
      pushToast({ kind: "error", title: "Mirror could not start", message: errorText(err) });
    } finally {
      setStarting(false);
    }
  };

  const stopMirror = async (id: string) => {
    setStoppingId(id);
    try {
      await api.stopMirror(id);
      await refreshMirrors();
      pushToast({ kind: "info", title: "Mirror session stopped" });
    } catch (err) {
      pushToast({ kind: "error", title: "Could not stop mirror", message: errorText(err) });
    } finally {
      setStoppingId(null);
    }
  };

  const stopAll = async () => {
    try {
      await api.stopAllMirrors();
      await refreshMirrors();
      setConfirmStopAll(false);
      pushToast({ kind: "info", title: "All mirror sessions stopped" });
    } catch (err) {
      pushToast({ kind: "error", title: "Could not stop mirrors", message: errorText(err) });
    }
  };

  const takeScreenshot = async (device: Device) => {
    setShotBusyId(device.id);
    try {
      const res = await api.takeScreenshot(device.id);
      setShot(res);
      setShotFor(deviceLabel(device));
    } catch (err) {
      pushToast({ kind: "error", title: "Screenshot failed", message: errorText(err) });
    } finally {
      setShotBusyId(null);
    }
  };

  const duplicateProfile = (p: ScrcpyProfile) => {
    setProfileError(null);
    setEditor({
      isNew: true,
      profile: {
        ...p,
        id: "",
        name: `${p.name} copy`.slice(0, 60),
        builtIn: false,
        options: { ...p.options },
        createdAt: 0,
        updatedAt: 0,
      },
    });
  };

  const editProfile = (p: ScrcpyProfile) => {
    setProfileError(null);
    setEditor({ isNew: false, profile: { ...p, options: { ...p.options } } });
  };

  const saveProfile = async () => {
    if (!editor) return;
    setSavingProfile(true);
    setProfileError(null);
    try {
      const saved = await api.saveProfile(editor.profile);
      const list = await api.listProfiles();
      setProfiles(list);
      setEditor(null);
      pushToast({ kind: "success", title: "Profile saved", message: `“${saved.name}” is ready to use.` });
    } catch (err) {
      setProfileError(errorText(err));
    } finally {
      setSavingProfile(false);
    }
  };

  const deleteProfile = async () => {
    if (!deleting) return;
    try {
      await api.deleteProfile(deleting.id);
      const list = await api.listProfiles();
      setProfiles(list);
      pushToast({ kind: "info", title: "Profile deleted", message: `“${deleting.name}” was removed.` });
      setDeleting(null);
    } catch (err) {
      pushToast({ kind: "error", title: "Could not delete profile", message: errorText(err) });
      setDeleting(null);
    }
  };

  const mirrorForDevice = (deviceId: string): MirrorInfo | undefined => mirrors.find((m) => m.deviceId === deviceId);
  const runningForSelected = Boolean(mirrorForDevice(selectedDevice));

  return (
    <PageBody>
      <PageHeader
        icon={MonitorPlay}
        title="Mirror Studio"
        description="Launch supervised scrcpy sessions with saved profiles. Every start is gated by the device's Screen viewing permission, and audio, input and clipboard are removed from the session unless separately granted."
        actions={
          <>
            <Button variant="secondary" size="sm" loading={refreshing} onClick={() => void doRefresh()}>
              <RotateCcw />
              Refresh
            </Button>
            <Button
              variant="danger-soft"
              size="sm"
              disabled={mirrors.length === 0}
              onClick={() => setConfirmStopAll(true)}
            >
              <Square />
              Stop all ({mirrors.length})
            </Button>
          </>
        }
      />

      <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
        <Stat icon={MonitorPlay} label="Active mirrors" value={mirrors.length} hint={mirrors.length ? "scrcpy processes supervised by MIRRORA" : "No mirror processes running"} tone={mirrors.length ? "success" : "default"} />
        <Stat icon={Smartphone} label="Ready to mirror" value={readyDevices.length} hint="Online, trusted, Screen viewing granted" tone={readyDevices.length ? "primary" : "default"} />
        <Stat icon={SlidersHorizontal} label="Profiles" value={profiles.length} hint={`Default: ${profiles.find((p) => p.id === settings.defaultMirrorProfileId)?.name ?? "auto"}`} />
        <Stat
          icon={Volume2}
          label="Audio-ready"
          value={readyDevices.filter((d) => hasPermission(d, "audio")).length}
          hint={`of ${readyDevices.length} ready ${readyDevices.length === 1 ? "device" : "devices"}`}
        />
      </div>

      <div className="grid gap-4 xl:grid-cols-[minmax(0,1.05fr)_minmax(0,0.95fr)]">
        {/* ------------------------------------------------ start session */}
        <Card className="flex flex-col gap-4 p-4 sm:p-5">
          <CardHeader
            icon={Sparkles}
            title="Start a mirror session"
            description="The scrcpy window opens separately. You can keep using MIRRORA while it runs."
          />

          {readyDevices.length === 0 ? (
            <Alert tone="warning" icon={TriangleExclamationPoint} title="No device is ready to mirror yet">
              Mirroring needs an ADB-authorized Android device that is online, trusted and has <strong>Screen viewing</strong> granted. Connect a device with a USB cable or pair it over ADB Wi-Fi in Connectivity.
              {gatedDevices.length > 0 ? (
                <div className="mt-2 flex flex-wrap items-center gap-2">
                  <Button size="xs" variant="secondary" onClick={() => openDevice(gatedDevices[0].id)}>
                    Review {deviceLabel(gatedDevices[0])}
                  </Button>
                  <span className="text-[11px] text-fg-subtle">
                    {gatedDevices.length === 1 ? "1 device is waiting for permission" : `${gatedDevices.length} devices are waiting for permission`}.
                  </span>
                </div>
              ) : null}
            </Alert>
          ) : (
            <>
              <div className="grid gap-3 sm:grid-cols-2">
                <Field label="Device" hint={selectedDeviceObj?.model ? `${selectedDeviceObj.manufacturer ?? ""} ${selectedDeviceObj.model}`.trim() : undefined}>
                  <DeviceSelect
                    devices={readyDevices}
                    value={selectedDevice}
                    onChange={setSelectedDevice}
                    placeholder="Choose a ready device…"
                  />
                </Field>
                <Field label="Mirror profile" hint={activeProfile?.description}>
                  <Select value={selectedProfile} onChange={(e) => setSelectedProfile(e.target.value)}>
                    {profiles.length === 0 ? <option value="builtin-balanced">Balanced (built-in)</option> : null}
                    {profiles.map((p) => (
                      <option key={p.id} value={p.id}>
                        {p.name}
                        {p.builtIn ? " · built-in" : " · custom"}
                      </option>
                    ))}
                  </Select>
                </Field>
              </div>

              {activeProfile ? (
                <div className="flex flex-wrap items-center gap-1.5">
                  {summarizeOptions(activeProfile.options).map((part) => (
                    <Badge key={part} tone="neutral">
                      {part}
                    </Badge>
                  ))}
                </div>
              ) : null}

              <ToggleRow
                title="Override profile for this session"
                description="Change a few options without editing the saved profile. Overrides apply only to this launch."
                checked={useOverrides}
                onCheckedChange={setUseOverrides}
              />

              {useOverrides ? (
                <div className="grid gap-2 sm:grid-cols-2">
                  <ToggleRow
                    title="Audio forwarding"
                    description="Requires the Audio permission; removed automatically otherwise."
                    checked={overrides.audio}
                    onCheckedChange={(v) => setOverrides((o) => ({ ...o, audio: v }))}
                  />
                  <ToggleRow
                    title="Keyboard & mouse input"
                    description="Requires Remote input permission."
                    checked={overrides.control}
                    onCheckedChange={(v) => setOverrides((o) => ({ ...o, control: v }))}
                  />
                  <ToggleRow
                    title="Clipboard autosync"
                    description="Requires Clipboard permission."
                    checked={overrides.clipboardAutosync}
                    onCheckedChange={(v) => setOverrides((o) => ({ ...o, clipboardAutosync: v }))}
                  />
                  <ToggleRow
                    title="Stay awake"
                    description="Keep the device screen on while mirroring."
                    checked={overrides.stayAwake}
                    onCheckedChange={(v) => setOverrides((o) => ({ ...o, stayAwake: v }))}
                  />
                  <ToggleRow
                    title="Always on top"
                    description="Keep the mirror window above other windows."
                    checked={overrides.alwaysOnTop}
                    onCheckedChange={(v) => setOverrides((o) => ({ ...o, alwaysOnTop: v }))}
                  />
                  <ToggleRow
                    title="Borderless window"
                    description="Remove the mirror window frame."
                    checked={overrides.borderless}
                    onCheckedChange={(v) => setOverrides((o) => ({ ...o, borderless: v }))}
                  />
                </div>
              ) : null}

              {selectedDeviceObj && !hasPermission(selectedDeviceObj, "remote_input") && (useOverrides ? overrides.control : activeProfile?.options.control) ? (
                <HonestNote>
                  Remote input is not granted for {deviceLabel(selectedDeviceObj)}, so the mirror will start view-only.
                </HonestNote>
              ) : null}
              {selectedDeviceObj && !hasPermission(selectedDeviceObj, "audio") && (useOverrides ? overrides.audio : activeProfile?.options.audio) ? (
                <HonestNote>
                  Audio is not granted for {deviceLabel(selectedDeviceObj)}, so the mirror will start without audio.
                </HonestNote>
              ) : null}

              <Separator />

              <div className="flex flex-wrap items-center gap-2">
                <Button variant="primary" loading={starting} disabled={!selectedDevice} onClick={() => void startMirror()}>
                  <MonitorPlay />
                  {runningForSelected ? "Start another session" : "Start mirroring"}
                </Button>
                <Button
                  variant="secondary"
                  loading={shotBusyId === selectedDevice}
                  disabled={!selectedDeviceObj || !canMirror(selectedDeviceObj)}
                  title="Capture the device screen now as a PNG"
                  onClick={() => selectedDeviceObj && void takeScreenshot(selectedDeviceObj)}
                >
                  <Camera />
                  Screenshot
                </Button>
                <span className="text-[11.5px] text-fg-subtle">Origin: Mirror Studio · logs saved under data/logs</span>
              </div>
            </>
          )}
        </Card>

        {/* ------------------------------------------------ active mirrors */}
        <Card className="flex flex-col gap-4 p-4 sm:p-5">
          <CardHeader
            icon={MonitorPlay}
            title="Active sessions"
            description="Live scrcpy processes started by MIRRORA. A session ends automatically when its process exits."
            action={<Badge tone={mirrors.length ? "success" : "neutral"}>{mirrors.length} running</Badge>}
          />
          {mirrors.length === 0 ? (
            <EmptyState
              compact
              icon={MonitorPlay}
              title="No active mirror sessions"
              description="Start one from the left. MIRRORA launches scrcpy directly with a validated argument list — it never runs a shell."
            />
          ) : (
            <div className="flex flex-col gap-3">
              {mirrors.map((m) => {
                const dev = devices.find((d) => d.id === m.deviceId);
                return (
                  <div key={m.id} className="rounded-xl border border-line bg-surface-2/50 p-3.5">
                    <div className="flex flex-wrap items-start justify-between gap-3">
                      <div className="min-w-0">
                        <div className="flex flex-wrap items-center gap-2">
                          <StatusDot tone="success" pulse />
                          <p className="truncate text-[13.5px] font-bold text-fg">{m.deviceName}</p>
                          <Badge tone="primary">{m.profileName}</Badge>
                          {m.recording ? <Badge tone="danger">Recording</Badge> : null}
                          {m.experimentalVirtualDisplay ? <Badge tone="warning">Experimental virtual display</Badge> : null}
                        </div>
                        <p className="mt-1 text-xs text-fg-muted">
                          {m.windowTitle} · PID {m.pid} · started {formatDateTime(m.startedAt)} ({Math.max(0, Math.round((now - m.startedAt) / 1000))}s ago)
                        </p>
                        <div className="mt-2 flex flex-wrap gap-1.5">
                          <Badge tone={m.audio ? "success" : "muted"}>
                            {m.audio ? <Volume2 /> : <VolumeX />}
                            {m.audio ? "Audio" : "No audio"}
                          </Badge>
                          <Badge tone={m.control ? "success" : "neutral"}>{m.control ? "Input enabled" : "View only"}</Badge>
                          <Badge tone="neutral">Origin: {dev ? "Mirror Studio" : "Automation / Space"}</Badge>
                        </div>
                      </div>
                      <div className="flex shrink-0 flex-wrap items-center gap-1.5">
                        <Button
                          size="xs"
                          variant="secondary"
                          loading={shotBusyId === m.deviceId}
                          disabled={!dev || !canMirror(dev)}
                          title={dev && canMirror(dev) ? "Capture the device screen" : "Device must be online, trusted and permitted"}
                          onClick={() => dev && void takeScreenshot(dev)}
                        >
                          <Camera />
                          Screenshot
                        </Button>
                        <Button size="xs" variant="danger-soft" loading={stoppingId === m.id} onClick={() => void stopMirror(m.id)}>
                          <Square />
                          Stop
                        </Button>
                      </div>
                    </div>
                    {m.notes.length > 0 ? (
                      <ul className="mt-2.5 flex list-disc flex-col gap-1 rounded-lg border border-warning/20 bg-warning-soft px-3 py-2 pl-6 text-[11.5px] leading-relaxed text-fg-muted">
                        {m.notes.map((n) => (
                          <li key={n}>{n}</li>
                        ))}
                      </ul>
                    ) : null}
                  </div>
                );
              })}
            </div>
          )}
          <HonestNote>
            scrcpy renders the mirror in its own native window; MIRRORA supervises the process and does not embed the video stream. If a
            device is disconnected while mirroring, the session closes and its record is marked failed.
          </HonestNote>
        </Card>
      </div>

      {/* ------------------------------------------------------- profiles */}
      <Card className="flex flex-col gap-4 p-4 sm:p-5">
        <CardHeader
          icon={SlidersHorizontal}
          title="Mirror profiles"
          description="Built-in profiles can be duplicated but not edited. Custom profiles can be changed or removed unless they are the default."
          action={
            <Button
              size="sm"
              variant="secondary"
              onClick={() =>
                setEditor({
                  isNew: true,
                  profile: {
                    id: "",
                    name: "",
                    description: "",
                    builtIn: false,
                    options: { ...DEFAULT_OPTIONS },
                    createdAt: 0,
                    updatedAt: 0,
                  },
                })
              }
            >
              <Plus />
              New profile
            </Button>
          }
        />
        {profiles.length === 0 ? (
          <EmptyState compact icon={SlidersHorizontal} title="No profiles available" description="Create a custom profile to get started." />
        ) : (
          <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
            {profiles.map((p) => {
              const isDefault = settings.defaultMirrorProfileId === p.id;
              return (
                <div key={p.id} className="flex flex-col gap-3 rounded-xl border border-line bg-surface-2/50 p-3.5">
                  <div className="flex items-start justify-between gap-2">
                    <div className="min-w-0">
                      <div className="flex flex-wrap items-center gap-2">
                        <p className="text-[13.5px] font-bold text-fg">{p.name}</p>
                        {p.builtIn ? <Badge tone="neutral">Built-in</Badge> : <Badge tone="primary">Custom</Badge>}
                        {isDefault ? (
                          <Badge tone="success">
                            <CircleCheck />
                            Default
                          </Badge>
                        ) : null}
                      </div>
                      <p className="mt-1 text-xs leading-relaxed text-fg-muted">{p.description || "No description."}</p>
                    </div>
                  </div>
                  <div className="flex flex-wrap gap-1.5">
                    {summarizeOptions(p.options).map((part) => (
                      <Badge key={part} tone="neutral">
                        {part}
                      </Badge>
                    ))}
                  </div>
                  <div className="mt-auto flex flex-wrap items-center gap-1.5">
                    <Button size="xs" variant="secondary" onClick={() => duplicateProfile(p)}>
                      <Copy />
                      Duplicate
                    </Button>
                    {!p.builtIn ? (
                      <>
                        <Button size="xs" variant="ghost" onClick={() => editProfile(p)}>
                          <Pencil />
                          Edit
                        </Button>
                        <Button
                          size="xs"
                          variant="ghost"
                          disabled={isDefault}
                          title={isDefault ? "Choose another default in Settings before deleting this profile" : "Delete profile"}
                          onClick={() => setDeleting(p)}
                        >
                          <Trash />
                          Delete
                        </Button>
                      </>
                    ) : null}
                    {!isDefault ? (
                      <Button
                        size="xs"
                        variant="ghost"
                        className="ml-auto"
                        onClick={() =>
                          void updateSettings({ defaultMirrorProfileId: p.id }).then(() =>
                            pushToast({ kind: "success", title: "Default profile updated", message: `“${p.name}” is now the default.` }),
                          )
                        }
                      >
                        Set default
                      </Button>
                    ) : null}
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </Card>

      {/* --------------------------------------------------- screenshot modal */}
      <Dialog
        open={!!shot}
        onClose={() => setShot(null)}
        title={`Screenshot${shotFor ? ` · ${shotFor}` : ""}`}
        description={shot?.width && shot?.height ? `${shot.width} × ${shot.height} px · saved as PNG` : "PNG saved to the MIRRORA data folder"}
        icon={<Camera className="size-4" />}
        size="lg"
        footer={
          <>
            <Button
              variant="secondary"
              onClick={() => shot && void revealItemInDir(shot.path).catch(() => undefined)}
            >
              <FolderOpen />
              Reveal file
            </Button>
            <Button variant="primary" onClick={() => setShot(null)}>
              Done
            </Button>
          </>
        }
      >
        {shot ? (
          <div className="flex flex-col gap-3">
            <div className="overflow-hidden rounded-xl border border-line bg-black/40">
              <img src={shot.dataUrl} alt={`Screenshot from ${shotFor || "device"}`} className="mx-auto max-h-[46vh] w-auto max-w-full object-contain" />
            </div>
            <div className="flex items-center gap-2 rounded-lg border border-line bg-surface-2/60 px-3 py-2">
              <code className="min-w-0 flex-1 break-all font-mono text-[11px] text-fg-muted">{shot.path}</code>
              <CopyButton text={shot.path} label="Copy path" variant="secondary" />
            </div>
          </div>
        ) : null}
      </Dialog>

      {/* --------------------------------------------------- profile editor */}
      <Dialog
        open={!!editor}
        onClose={() => {
          if (!savingProfile) setEditor(null);
        }}
        title={editor?.isNew ? (editor.profile.id ? "Duplicate profile" : "New mirror profile") : "Edit mirror profile"}
        description="Profiles are stored locally and only shape the scrcpy argument list. Permission checks still run at every start."
        icon={<SlidersHorizontal className="size-4" />}
        size="lg"
        dismissible={!savingProfile}
        footer={
          <>
            <Button variant="ghost" disabled={savingProfile} onClick={() => setEditor(null)}>
              Cancel
            </Button>
            <Button variant="primary" loading={savingProfile} onClick={() => void saveProfile()}>
              <Save />
              Save profile
            </Button>
          </>
        }
      >
        {editor ? (
          <div className="flex flex-col gap-4">
            {profileError ? (
              <Alert tone="danger" icon={TriangleExclamationPoint} title="Profile was not saved">
                {profileError}
              </Alert>
            ) : null}
            <div className="grid gap-3 sm:grid-cols-2">
              <Field label="Name" hint="1–60 characters.">
                <Input
                  data-autofocus
                  maxLength={60}
                  value={editor.profile.name}
                  placeholder="e.g. Crisp over USB"
                  onChange={(e) =>
                    setEditor({ ...editor, profile: { ...editor.profile, name: e.target.value } })
                  }
                />
              </Field>
              <Field label="Description" hint="Up to 300 characters.">
                <Input
                  maxLength={300}
                  value={editor.profile.description}
                  placeholder="When should this profile be used?"
                  onChange={(e) =>
                    setEditor({ ...editor, profile: { ...editor.profile, description: e.target.value } })
                  }
                />
              </Field>
            </div>

            <Separator />
            <p className="text-xs font-bold uppercase tracking-[0.1em] text-fg-subtle">Video & audio</p>
            <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
              <NumberField
                label="Max size"
                hint="Longest edge in px. Blank keeps native resolution."
                value={editor.profile.options.maxSize}
                placeholder="Native"
                min={320}
                max={7680}
                step={80}
                suffix="px"
                onChange={(v) =>
                  setEditor({ ...editor, profile: { ...editor.profile, options: { ...editor.profile.options, maxSize: v } } })
                }
              />
              <NumberField
                label="Max FPS"
                hint="Upper frame-rate bound."
                value={editor.profile.options.maxFps}
                placeholder="60"
                min={1}
                max={240}
                suffix="fps"
                onChange={(v) =>
                  setEditor({ ...editor, profile: { ...editor.profile, options: { ...editor.profile.options, maxFps: v } } })
                }
              />
              <NumberField
                label="Video bit rate"
                hint="Encoded video bitrate."
                value={editor.profile.options.videoBitRate === null ? null : Math.round(editor.profile.options.videoBitRate / 1_000_000)}
                placeholder="8"
                min={1}
                max={100}
                step={1}
                suffix="Mbps"
                onChange={(v) =>
                  setEditor({
                    ...editor,
                    profile: { ...editor.profile, options: { ...editor.profile.options, videoBitRate: v === null ? null : Math.round(v * 1_000_000) } },
                  })
                }
              />
              <NumberField
                label="Audio bit rate"
                hint="Opus bitrate when audio is on."
                value={editor.profile.options.audioBitRate === null ? null : Math.round(editor.profile.options.audioBitRate / 1000)}
                placeholder="128"
                min={32}
                max={512}
                step={16}
                suffix="kbps"
                onChange={(v) =>
                  setEditor({
                    ...editor,
                    profile: { ...editor.profile, options: { ...editor.profile.options, audioBitRate: v === null ? null : Math.round(v * 1000) } },
                  })
                }
              />
            </div>

            <div className="grid gap-2 sm:grid-cols-2">
              <ToggleRow
                title="Audio forwarding"
                description="Needs the Audio permission; silently removed at launch without it."
                checked={editor.profile.options.audio}
                onCheckedChange={(v) =>
                  setEditor({ ...editor, profile: { ...editor.profile, options: { ...editor.profile.options, audio: v } } })
                }
              />
              <ToggleRow
                title="Keyboard & mouse control"
                description="Needs the Remote input permission to stay enabled."
                checked={editor.profile.options.control}
                onCheckedChange={(v) =>
                  setEditor({ ...editor, profile: { ...editor.profile, options: { ...editor.profile.options, control: v } } })
                }
              />
              <ToggleRow
                title="Clipboard autosync"
                description="Needs the Clipboard permission; lets scrcpy sync the device clipboard."
                checked={editor.profile.options.clipboardAutosync}
                onCheckedChange={(v) =>
                  setEditor({ ...editor, profile: { ...editor.profile, options: { ...editor.profile.options, clipboardAutosync: v } } })
                }
              />
              <ToggleRow
                title="Stay awake"
                description="Keep the device screen on while the mirror is open."
                checked={editor.profile.options.stayAwake}
                onCheckedChange={(v) =>
                  setEditor({ ...editor, profile: { ...editor.profile, options: { ...editor.profile.options, stayAwake: v } } })
                }
              />
              <ToggleRow
                title="Turn device screen off"
                description="The physical display is blanked while mirroring continues."
                checked={editor.profile.options.turnScreenOff}
                onCheckedChange={(v) =>
                  setEditor({ ...editor, profile: { ...editor.profile, options: { ...editor.profile.options, turnScreenOff: v } } })
                }
              />
              <ToggleRow
                title="Always on top"
                description="The mirror window stays above other windows."
                checked={editor.profile.options.alwaysOnTop}
                onCheckedChange={(v) =>
                  setEditor({ ...editor, profile: { ...editor.profile, options: { ...editor.profile.options, alwaysOnTop: v } } })
                }
              />
              <ToggleRow
                title="Borderless window"
                description="Remove the operating-system window frame."
                checked={editor.profile.options.borderless}
                onCheckedChange={(v) =>
                  setEditor({ ...editor, profile: { ...editor.profile, options: { ...editor.profile.options, borderless: v } } })
                }
              />
            </div>

            <Separator />
            <p className="text-xs font-bold uppercase tracking-[0.1em] text-fg-subtle">Window & launch</p>
            <div className="grid gap-3 sm:grid-cols-2">
              <Field label="Window title" hint="Leave blank to use “MIRRORA · Device name”.">
                <Input
                  value={editor.profile.options.windowTitle ?? ""}
                  placeholder="MIRRORA mirror"
                  onChange={(e) =>
                    setEditor({
                      ...editor,
                      profile: { ...editor.profile, options: { ...editor.profile.options, windowTitle: e.target.value.trim() ? e.target.value : null } },
                    })
                  }
                />
              </Field>
              <Field label="Start app" hint="Optional Android package name to open right after connecting.">
                <Input
                  value={editor.profile.options.startApp ?? ""}
                  placeholder="com.example.app"
                  onChange={(e) =>
                    setEditor({
                      ...editor,
                      profile: { ...editor.profile, options: { ...editor.profile.options, startApp: e.target.value.trim() ? e.target.value.trim() : null } },
                    })
                  }
                />
              </Field>
              <Field label="Virtual display (experimental)" hint="scrcpy --new-display value, e.g. 1280x720. Depends on the device's Android build.">
                <Input
                  value={editor.profile.options.newDisplay ?? ""}
                  placeholder="Off"
                  onChange={(e) =>
                    setEditor({
                      ...editor,
                      profile: { ...editor.profile, options: { ...editor.profile.options, newDisplay: e.target.value.trim() ? e.target.value.trim() : null } },
                    })
                  }
                />
              </Field>
              <Field label="Crop" hint="Optional width:height:x:y region in the device's natural orientation.">
                <Input
                  value={editor.profile.options.crop ?? ""}
                  placeholder="Full screen"
                  onChange={(e) =>
                    setEditor({
                      ...editor,
                      profile: { ...editor.profile, options: { ...editor.profile.options, crop: e.target.value.trim() ? e.target.value.trim() : null } },
                    })
                  }
                />
              </Field>
            </div>
            <HonestNote>
              A headless option and recording settings are managed by Recording Studio, not by profiles. Gamepad forwarding is not
              offered by this build.
            </HonestNote>
          </div>
        ) : null}
      </Dialog>

      <ConfirmDialog
        open={confirmStopAll}
        onClose={() => setConfirmStopAll(false)}
        onConfirm={() => void stopAll()}
        title="Stop all mirror sessions?"
        description={`${mirrors.length} running scrcpy ${mirrors.length === 1 ? "process will be closed" : "processes will be closed"}. Active recordings are finalized by scrcpy when it exits.`}
        confirmLabel="Stop all mirrors"
        tone="danger"
        icon={<Square className="size-4" />}
      />

      <ConfirmDialog
        open={!!deleting}
        onClose={() => setDeleting(null)}
        onConfirm={() => void deleteProfile()}
        title={`Delete “${deleting?.name ?? ""}”?`}
        description="The profile is removed from disk. Active sessions keep running with the options they started with."
        confirmLabel="Delete profile"
        tone="danger"
        icon={<Trash className="size-4" />}
      />
    </PageBody>
  );
}
