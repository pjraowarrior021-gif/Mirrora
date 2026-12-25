import * as React from "react";
import {
  AudioLines,
  CircleCheck,
  Headphones,
  Mic,
  MonitorPlay,
  Play,
  RefreshCw,
  ShieldCheck,
  SlidersHorizontal,
  Smartphone,
  Square,
  TriangleExclamationPoint,
  Volume2,
} from "lucide-react";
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
  Label,
  Select,
  Stat,
  StatusDot,
} from "@/components/ui/primitives";
import { DeviceSelect, deviceLabel } from "@/components/DeviceSelect";
import { formatDateTime } from "@/lib/format";
import { refreshMirrors } from "@/lib/actions";
import type { Device, ScrcpyOptions } from "@/lib/types";

function hasPermission(device: Device, permission: string): boolean {
  const grant = device.permissions.find((p) => p.permission === permission);
  if (!grant) return false;
  return grant.expiresAt === null || grant.expiresAt > Date.now();
}

function audioReady(d: Device): boolean {
  return (
    d.online &&
    d.status === "online" &&
    d.trust === "trusted" &&
    d.kind.startsWith("android") &&
    hasPermission(d, "screen_view") &&
    hasPermission(d, "audio")
  );
}

const AUDIO_CODECS = [
  { value: "opus", label: "Opus (recommended)" },
  { value: "aac", label: "AAC" },
  { value: "flac", label: "FLAC (lossless)" },
  { value: "raw", label: "Raw PCM" },
];

const AUDIO_SOURCES = [
  { value: "output", label: "Device output (default mix)" },
  { value: "playback", label: "Playback stream" },
  { value: "mic", label: "Microphone" },
  { value: "mic-unprocessed", label: "Microphone · unprocessed" },
  { value: "mic-camcorder", label: "Microphone · camcorder" },
  { value: "mic-voice-recognition", label: "Microphone · voice recognition" },
  { value: "mic-voice-communication", label: "Microphone · voice communication" },
  { value: "voice-call", label: "Voice call" },
  { value: "voice-call-uplink", label: "Voice call · uplink" },
  { value: "voice-call-downlink", label: "Voice call · downlink" },
  { value: "voice-performance", label: "Voice performance" },
];

const BITRATES = [64, 96, 128, 160, 192, 256, 320];

export default function AudioStudioPage() {
  const devices = useAppStore((s) => s.devices);
  const profiles = useAppStore((s) => s.profiles);
  const mirrors = useAppStore((s) => s.mirrors);
  const settings = useAppStore((s) => s.settings);
  const openDevice = useAppStore((s) => s.openDevice);
  const pushToast = useAppStore((s) => s.pushToast);

  const ready = React.useMemo(() => devices.filter(audioReady), [devices]);
  const missingAudio = React.useMemo(
    () =>
      devices.filter(
        (d) =>
          d.online &&
          d.trust === "trusted" &&
          d.kind.startsWith("android") &&
          hasPermission(d, "screen_view") &&
          !hasPermission(d, "audio"),
      ),
    [devices],
  );
  const missingBoth = React.useMemo(
    () =>
      devices.filter(
        (d) => d.online && d.trust === "trusted" && d.kind.startsWith("android") && !hasPermission(d, "screen_view"),
      ),
    [devices],
  );

  const defaultProfileId = settings.defaultMirrorProfileId || "builtin-audio-focused";
  const [deviceId, setDeviceId] = React.useState("");
  const [profileId, setProfileId] = React.useState(defaultProfileId);
  const [codec, setCodec] = React.useState("opus");
  const [source, setSource] = React.useState("output");
  const [bitrateKbps, setBitrateKbps] = React.useState(160);
  const [starting, setStarting] = React.useState(false);
  const [stoppingId, setStoppingId] = React.useState<string | null>(null);
  const [refreshing, setRefreshing] = React.useState(false);

  React.useEffect(() => {
    if (deviceId && ready.some((d) => d.id === deviceId)) return;
    setDeviceId(ready[0]?.id ?? "");
  }, [ready, deviceId]);

  React.useEffect(() => {
    if (profiles.length > 0 && !profiles.some((p) => p.id === profileId)) {
      setProfileId(profiles.find((p) => p.id === defaultProfileId)?.id ?? profiles[0].id);
    }
  }, [profiles, profileId, defaultProfileId]);

  const profile = profiles.find((p) => p.id === profileId) ?? null;
  const device = devices.find((d) => d.id === deviceId) ?? null;
  const activeAudio = mirrors.filter((m) => m.audio);
  const audioProfiles = profiles.filter((p) => p.options.audio);

  const doRefresh = async () => {
    setRefreshing(true);
    try {
      const list = await api.listActiveMirrors();
      useAppStore.setState({ mirrors: list });
    } catch (err) {
      pushToast({ kind: "error", title: "Could not refresh audio sessions", message: errorText(err) });
    } finally {
      setRefreshing(false);
    }
  };

  const start = async () => {
    if (!device) return;
    setStarting(true);
    try {
      const base: ScrcpyOptions = profile?.options ?? {
        maxSize: 1280,
        maxFps: 30,
        videoBitRate: 4_000_000,
        videoCodec: null,
        audio: true,
        audioBitRate: 160_000,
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
      const options: ScrcpyOptions = {
        ...base,
        audio: true,
        audioBitRate: bitrateKbps * 1000,
        audioCodec: codec,
        audioSource: source === "output" ? null : source,
        // Audio Studio does not offer recording or headless runs.
        recordPath: null,
        recordFormat: null,
        noWindow: false,
      };
      const info = await api.startMirror({
        deviceId: device.id,
        profileId: null,
        options,
        origin: "audio",
      });
      await refreshMirrors();
      pushToast({
        kind: "success",
        title: "Audio session started",
        message: info.audio
          ? `${deviceLabel(device)} · ${codec} at ${bitrateKbps} kbps. Audio plays with the mirror window.`
          : "The mirror started without audio. Check the Audio permission and scrcpy version.",
      });
    } catch (err) {
      pushToast({ kind: "error", title: "Audio session could not start", message: errorText(err) });
    } finally {
      setStarting(false);
    }
  };

  const stop = async (id: string) => {
    setStoppingId(id);
    try {
      await api.stopMirror(id);
      await refreshMirrors();
      pushToast({ kind: "info", title: "Mirror session stopped" });
    } catch (err) {
      pushToast({ kind: "error", title: "Could not stop session", message: errorText(err) });
    } finally {
      setStoppingId(null);
    }
  };

  return (
    <PageBody>
      <PageHeader
        icon={AudioLines}
        title="Audio Studio"
        description="Forward your Android device's audio to this PC through scrcpy, with explicit control over codec, bitrate and source. Audio only runs inside a supervised mirror session and only when the device's Audio permission is granted."
        actions={
          <Button variant="secondary" size="sm" loading={refreshing} onClick={() => void doRefresh()}>
            <RefreshCw />
            Refresh
          </Button>
        }
      />

      <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
        <Stat icon={Headphones} label="Audio-ready devices" value={ready.length} hint="Online, trusted, Screen viewing + Audio granted" tone={ready.length ? "success" : "default"} />
        <Stat icon={Volume2} label="Audio sessions" value={activeAudio.length} hint={`${mirrors.length} mirror ${mirrors.length === 1 ? "session" : "sessions"} running in total`} tone={activeAudio.length ? "primary" : "default"} />
        <Stat icon={SlidersHorizontal} label="Audio-enabled profiles" value={audioProfiles.length} hint="Profiles that request audio forwarding" />
        <Stat icon={Mic} label="Waiting for Audio permission" value={missingAudio.length} hint="Grant Audio on the device panel" tone={missingAudio.length ? "warning" : "default"} />
      </div>

      {missingAudio.length > 0 || missingBoth.length > 0 ? (
        <Alert tone="info" icon={ShieldCheck} title="Audio requires two independent grants">
          A device needs <strong>Screen viewing</strong> (scrcpy needs a video stream to attach audio) and <strong>Audio</strong>.{" "}
          {missingAudio.length > 0 ? (
            <>
              Missing Audio on{" "}
              {missingAudio.map((d, i) => (
                <React.Fragment key={d.id}>
                  {i > 0 ? ", " : ""}
                  <button type="button" className="font-semibold text-primary-strong underline underline-offset-2" onClick={() => openDevice(d.id)}>
                    {deviceLabel(d)}
                  </button>
                </React.Fragment>
              ))}
              .{" "}
            </>
          ) : null}
          {missingBoth.length > 0 ? <>Missing Screen viewing on {missingBoth.map((d) => deviceLabel(d)).join(", ")}.</> : null}{" "}
          Open a device from Devices or the list above to grant each permission separately.
        </Alert>
      ) : null}

      <div className="grid gap-4 xl:grid-cols-[minmax(0,1.05fr)_minmax(0,0.95fr)]">
        <Card className="flex flex-col gap-4 p-4 sm:p-5">
          <CardHeader
            icon={Volume2}
            title="Start an audio session"
            description="Launches scrcpy with audio forwarding enabled. A mirror window opens alongside the sound."
          />

          {ready.length === 0 ? (
            <EmptyState
              icon={AudioLines}
              title="No device is ready to forward audio"
              description="Connect an Android 11+ device over ADB, make sure it is trusted and online, then grant both Screen viewing and Audio permissions from the device panel."
              action={
                <Button variant="secondary" size="sm" onClick={() => openDevice(missingAudio[0]?.id ?? missingBoth[0]?.id ?? devices[0]?.id ?? null)} disabled={devices.length === 0}>
                  <Smartphone />
                  Open a device panel
                </Button>
              }
            />
          ) : (
            <>
              <div className="grid gap-3 sm:grid-cols-2">
                <Field label="Device" hint={device?.androidVersion ? `Android ${device.androidVersion}${device.model ? ` · ${device.model}` : ""}` : undefined}>
                  <DeviceSelect devices={ready} value={deviceId} onChange={setDeviceId} />
                </Field>
                <Field label="Base profile" hint={profile ? profile.description : "Choose which video settings accompany the audio."}>
                  <Select value={profileId} onChange={(e) => setProfileId(e.target.value)}>
                    {profiles.length === 0 ? <option value="builtin-audio-focused">Audio & control (built-in)</option> : null}
                    {profiles.map((p) => (
                      <option key={p.id} value={p.id}>
                        {p.name}
                        {p.options.audio ? "" : " · audio off (forced on)"}
                      </option>
                    ))}
                  </Select>
                </Field>
              </div>

              <div className="rounded-xl border border-line bg-surface-2/40 p-3.5">
                <p className="mb-3 flex items-center gap-2 text-xs font-bold uppercase tracking-[0.1em] text-fg-subtle">
                  <SlidersHorizontal className="size-3.5" /> Audio settings for this session
                </p>
                <div className="grid gap-3 sm:grid-cols-3">
                  <div className="flex flex-col gap-1.5">
                    <Label htmlFor="audio-codec">Codec</Label>
                    <Select id="audio-codec" value={codec} onChange={(e) => setCodec(e.target.value)}>
                      {AUDIO_CODECS.map((c) => (
                        <option key={c.value} value={c.value}>
                          {c.label}
                        </option>
                      ))}
                    </Select>
                  </div>
                  <div className="flex flex-col gap-1.5">
                    <Label htmlFor="audio-bitrate">Bitrate</Label>
                    <Select id="audio-bitrate" value={String(bitrateKbps)} onChange={(e) => setBitrateKbps(Number(e.target.value))}>
                      {BITRATES.map((b) => (
                        <option key={b} value={b}>
                          {b} kbps
                        </option>
                      ))}
                    </Select>
                  </div>
                  <div className="flex flex-col gap-1.5">
                    <Label htmlFor="audio-source">Source</Label>
                    <Select id="audio-source" value={source} onChange={(e) => setSource(e.target.value)}>
                      {AUDIO_SOURCES.map((s) => (
                        <option key={s.value} value={s.value}>
                          {s.label}
                        </option>
                      ))}
                    </Select>
                  </div>
                </div>
                <p className="mt-2.5 text-[11.5px] leading-relaxed text-fg-subtle">
                  {codec === "raw"
                    ? "Raw PCM is uncompressed and uses far more bandwidth; it is mainly useful for debugging."
                    : codec === "flac"
                      ? "FLAC is lossless and uses noticeably more bandwidth than Opus."
                      : `${AUDIO_CODECS.find((c) => c.value === codec)?.label ?? codec} at ${bitrateKbps} kbps.`}{" "}
                  {source === "output"
                    ? "The default output mix forwards media and notification sounds."
                    : `Source “${AUDIO_SOURCES.find((s) => s.value === source)?.label ?? source}” — microphone and call sources may be silent or blocked depending on Android version and app policy.`}
                </p>
              </div>

              {profile && !profile.options.audio ? (
                <Alert tone="info" icon={TriangleExclamationPoint} title="The selected profile has audio turned off">
                  Audio Studio turns audio on for this launch only. The saved profile “{profile.name}” is not modified.
                </Alert>
              ) : null}

              <div className="flex flex-wrap items-center gap-2">
                <Button variant="primary" loading={starting} disabled={!device} onClick={() => void start()}>
                  <Play />
                  Start audio session
                </Button>
                <Button variant="secondary" disabled={!device} onClick={() => device && openDevice(device.id)}>
                  <ShieldCheck />
                  Review permissions
                </Button>
              </div>
              <HonestNote>
                Audio forwarding requires Android 11 or newer and scrcpy 3+. Older devices will still mirror but stay silent; scrcpy’s
                log reports why. Recording audio to a file is not offered here — recordings capture video with audio only when started from
                Recording Studio with an audio-enabled profile.
              </HonestNote>
            </>
          )}
        </Card>

        <div className="flex flex-col gap-4">
          <Card className="flex flex-col gap-3 p-4 sm:p-5">
            <CardHeader
              icon={MonitorPlay}
              title="Sessions with audio"
              description="Every active mirror session, showing whether it actually negotiated audio."
              action={<Badge tone={activeAudio.length ? "success" : "neutral"}>{activeAudio.length} with audio</Badge>}
            />
            {mirrors.length === 0 ? (
              <EmptyState
                compact
                icon={AudioLines}
                title="No mirror sessions running"
                description="Audio is forwarded inside a scrcpy mirror session; start one to hear your device."
              />
            ) : (
              <div className="flex flex-col gap-2.5">
                {mirrors.map((m) => (
                  <div key={m.id} className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-line bg-surface-2/50 p-3">
                    <div className="min-w-0">
                      <div className="flex flex-wrap items-center gap-2">
                        <StatusDot tone="success" pulse />
                        <p className="truncate text-[13px] font-bold text-fg">{m.deviceName}</p>
                        <Badge tone={m.audio ? "success" : "muted"}>
                          <Volume2 />
                          {m.audio ? "Audio on" : "No audio"}
                        </Badge>
                      </div>
                      <p className="mt-1 text-[11.5px] text-fg-muted">
                        {m.profileName} · started {formatDateTime(m.startedAt)}
                      </p>
                      {m.notes.filter((n) => /audio/i.test(n)).map((n) => (
                        <p key={n} className="mt-1 text-[11.5px] text-warning">
                          {n}
                        </p>
                      ))}
                    </div>
                    <Button size="xs" variant="danger-soft" loading={stoppingId === m.id} onClick={() => void stop(m.id)}>
                      <Square />
                          Stop
                    </Button>
                  </div>
                ))}
              </div>
            )}
          </Card>

          <Card className="flex flex-col gap-3 p-4 sm:p-5">
            <CardHeader icon={Headphones} title="What Audio Studio covers" description="Capabilities and limits, stated plainly." />
            <ul className="flex flex-col gap-2.5 text-xs leading-relaxed text-fg-muted">
              <li className="flex items-start gap-2">
                <CircleCheck className="mt-0.5 size-4 shrink-0 text-success" />
                <span>
                  <strong className="text-fg">Device → PC playback</strong> with Opus, AAC, FLAC or raw PCM; bitrate and source are
                  chosen per session.
                </span>
              </li>
              <li className="flex items-start gap-2">
                <CircleCheck className="mt-0.5 size-4 shrink-0 text-success" />
                <span>
                  <strong className="text-fg">Microphone capture</strong> from the device is available through the mic audio sources when
                  Android permits it.
                </span>
              </li>
              <li className="flex items-start gap-2">
                <TriangleExclamationPoint className="mt-0.5 size-4 shrink-0 text-warning" />
                <span>
                  <strong className="text-fg">Not implemented:</strong> audio over MIRRORA Link, PC audio sent to the phone, call-audio
                  routing controls, live waveform metering and audio-only recording.
                </span>
              </li>
            </ul>
            <HonestNote>
              Audio plays on this PC’s default output device. MIRRORA checks the Audio permission before starting and removes audio from
              the session if it is missing, recording a note on the session instead of failing silently.
            </HonestNote>
          </Card>
        </div>
      </div>
    </PageBody>
  );
}
