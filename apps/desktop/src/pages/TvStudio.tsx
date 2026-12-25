import * as React from "react";
import {
  ArrowLeft,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ChevronUp,
  CircleDot,
  CirclePlay,
  ExternalLink,
  FastForward,
  House,
  Info,
  Pause,
  Play,
  Power,
  RefreshCw,
  Rewind,
  Send,
  SkipBack,
  SkipForward,
  Square,
  TriangleExclamationPoint,
  Tv,
  Volume1,
  Volume2,
  VolumeX,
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
  CopyButton,
  EmptyState,
  Field,
  HonestNote,
  Input,
  Select,
  Stat,
  StatusDot,
} from "@/components/ui/primitives";
import { DeviceSelect, deviceLabel } from "@/components/DeviceSelect";
import { TV_KEYS, type TvKey } from "@/lib/constants";
import { useNow } from "@/lib/hooks";
import { refreshDevices } from "@/lib/actions";
import type { Device } from "@/lib/types";

function hasPermission(device: Device, permission: string): boolean {
  const grant = device.permissions.find((p) => p.permission === permission);
  if (!grant) return false;
  return grant.expiresAt === null || grant.expiresAt > Date.now();
}

function remoteReady(d: Device): boolean {
  return d.online && d.status === "online" && d.trust === "trusted" && d.kind.startsWith("android") && hasPermission(d, "remote_input");
}

function keyOf(code: number): TvKey {
  return TV_KEYS.find((k) => k.keycode === code) ?? { keycode: code, label: `Key ${code}`, icon: "ok" };
}

function KeyGlyph({ icon }: { icon: TvKey["icon"] }) {
  switch (icon) {
    case "power":
      return <Power />;
    case "home":
      return <House />;
    case "back":
      return <ArrowLeft />;
    case "menu":
      return <ExternalLink />;
    case "up":
      return <ChevronUp />;
    case "down":
      return <ChevronDown />;
    case "left":
      return <ChevronLeft />;
    case "right":
      return <ChevronRight />;
    case "ok":
      return <CircleDot />;
    case "volume_up":
      return <Volume2 />;
    case "volume_down":
      return <Volume1 />;
    case "mute":
      return <VolumeX />;
    case "channel_up":
      return <ChevronUp />;
    case "channel_down":
      return <ChevronDown />;
    case "play_pause":
      return <CirclePlay />;
    case "play":
      return <Play />;
    case "pause":
      return <Pause />;
    case "stop":
      return <Square />;
    case "prev":
      return <SkipBack />;
    case "next":
      return <SkipForward />;
    case "rewind":
      return <Rewind />;
    case "fast_forward":
      return <FastForward />;
    case "info":
      return <Info />;
    case "input":
      return <Tv />;
    default:
      return <CircleDot />;
  }
}

function RemoteKeyButton({
  item,
  onPress,
  loading,
  disabled,
  variant = "secondary",
  className,
  compact,
}: {
  item: TvKey;
  onPress: (item: TvKey) => void;
  loading: boolean;
  disabled: boolean;
  variant?: "secondary" | "primary" | "danger-soft" | "ghost";
  className?: string;
  compact?: boolean;
}) {
  return (
    <Button
      variant={variant}
      size={compact ? "sm" : "md"}
      disabled={disabled || loading}
      loading={loading}
      aria-label={item.label}
      title={item.label}
      className={className}
      onClick={() => onPress(item)}
    >
      {loading ? null : <KeyGlyph icon={item.icon} />}
      {compact ? null : <span>{item.label}</span>}
    </Button>
  );
}

const MIME_OPTIONS = [
  { value: "text/uri-list", label: "Web link (text/uri-list)" },
  { value: "video/mp4", label: "Video · MP4" },
  { value: "video/*", label: "Video · any" },
  { value: "audio/mpeg", label: "Audio · MPEG" },
  { value: "audio/*", label: "Audio · any" },
  { value: "image/jpeg", label: "Image · JPEG" },
  { value: "image/png", label: "Image · PNG" },
];

export default function TvStudioPage() {
  const devices = useAppStore((s) => s.devices);
  const mdns = useAppStore((s) => s.mdnsServices);
  const setMdns = useAppStore((s) => s.setMdns);
  const openDevice = useAppStore((s) => s.openDevice);
  const pushToast = useAppStore((s) => s.pushToast);
  const now = useNow(15_000);

  const readyDevices = React.useMemo(() => devices.filter(remoteReady), [devices]);
  const gatedDevices = React.useMemo(
    () =>
      devices.filter(
        (d) => d.online && d.trust === "trusted" && d.kind.startsWith("android") && !hasPermission(d, "remote_input"),
      ),
    [devices],
  );
  const androidTvs = React.useMemo(() => devices.filter((d) => d.kind === "android_tv"), [devices]);

  const [selectedId, setSelectedId] = React.useState("");
  const [sendingKey, setSendingKey] = React.useState<number | null>(null);
  const [lastSent, setLastSent] = React.useState<{ label: string; at: number } | null>(null);
  const [remoteError, setRemoteError] = React.useState<string | null>(null);

  const [url, setUrl] = React.useState("");
  const [mime, setMime] = React.useState("text/uri-list");
  const [sendingUrl, setSendingUrl] = React.useState(false);
  const [urlFeedback, setUrlFeedback] = React.useState<{ kind: "ok" | "error"; text: string } | null>(null);

  const [scanning, setScanning] = React.useState(false);
  const [refreshing, setRefreshing] = React.useState(false);

  React.useEffect(() => {
    if (selectedId && readyDevices.some((d) => d.id === selectedId)) return;
    // Prefer an Android TV when several devices are eligible.
    const preferred = readyDevices.find((d) => d.kind === "android_tv") ?? readyDevices[0];
    setSelectedId(preferred?.id ?? "");
  }, [readyDevices, selectedId]);

  const selected = devices.find((d) => d.id === selectedId) ?? null;

  const sendKey = async (item: TvKey) => {
    if (!selected) return;
    setSendingKey(item.keycode);
    setRemoteError(null);
    try {
      await api.tvRemoteKey(selected.id, item.keycode);
      setLastSent({ label: item.label, at: Date.now() });
    } catch (err) {
      const msg = errorText(err);
      setRemoteError(msg);
      pushToast({ kind: "error", title: `“${item.label}” was not sent`, message: msg });
    } finally {
      setSendingKey(null);
    }
  };

  const sendUrl = async () => {
    if (!selected) return;
    const trimmed = url.trim();
    if (!/^https?:\/\//i.test(trimmed)) {
      setUrlFeedback({ kind: "error", text: "Enter an http:// or https:// URL." });
      return;
    }
    setSendingUrl(true);
    setUrlFeedback(null);
    try {
      await api.tvCastUrl(selected.id, trimmed, mime || null);
      setUrlFeedback({
        kind: "ok",
        text: `Asked ${deviceLabel(selected)} to open the URL with an Android VIEW intent (${mime || "text/uri-list"}). Whatever handles that type on the device decides what plays.`,
      });
      setUrl("");
    } catch (err) {
      setUrlFeedback({ kind: "error", text: errorText(err) });
    } finally {
      setSendingUrl(false);
    }
  };

  const scanServices = async () => {
    setScanning(true);
    try {
      const services = await api.getMdnsServices();
      setMdns(services);
      pushToast({
        kind: "info",
        title: "Local network scan finished",
        message: services.length ? `${services.length} mDNS service${services.length === 1 ? "" : "s"} discovered.` : "No mDNS services answered.",
      });
    } catch (err) {
      pushToast({ kind: "error", title: "Discovery failed", message: errorText(err) });
    } finally {
      setScanning(false);
    }
  };

  const refreshAll = async () => {
    setRefreshing(true);
    await refreshDevices({ quiet: true });
    setRefreshing(false);
  };

  const disabled = !selected;

  return (
    <PageBody>
      <PageHeader
        icon={Tv}
        title="TV Studio"
        description="Control an Android TV (or any ADB-authorized Android device) with real key events, and hand media URLs to it with an Android VIEW intent. No casting protocol is emulated."
        actions={
          <Button variant="secondary" size="sm" loading={refreshing} onClick={() => void refreshAll()}>
            <RefreshCw />
            Refresh devices
          </Button>
        }
      />

      <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
        <Stat icon={Tv} label="Android TVs known" value={androidTvs.length} hint={androidTvs.filter((d) => d.online).length + " online"} />
        <Stat icon={CircleDot} label="Remotes ready" value={readyDevices.length} hint="Online, trusted, Remote input granted" tone={readyDevices.length ? "success" : "default"} />
        <Stat icon={VolumeX} label="Missing Remote input" value={gatedDevices.length} hint="Grant Remote input on the device panel" tone={gatedDevices.length ? "warning" : "default"} />
        <Stat icon={Tv} label="mDNS services" value={mdns.length} hint="Discovery results only — not a cast session" />
      </div>

      <div className="grid gap-4 xl:grid-cols-[minmax(0,1fr)_minmax(0,0.85fr)]">
        {/* ------------------------------------------------------ remote */}
        <Card className="flex flex-col gap-4 p-4 sm:p-5">
          <CardHeader
            icon={Tv}
            title="Remote control"
            description="Keys are sent with `adb shell input keyevent`. Every press writes an audit entry."
            action={
              lastSent ? (
                <Badge tone="success">
                  Last key: {lastSent.label} · {Math.max(0, Math.round((now - lastSent.at) / 1000))}s ago
                </Badge>
              ) : null
            }
          />

          {readyDevices.length === 0 ? (
            <Alert tone="warning" icon={TriangleExclamationPoint} title="No device can receive remote keys yet">
              Remote keys need an online, trusted Android device with the <strong>Remote input</strong> permission. Grant it from the device panel — MIRRORA never grants it for you.
              {gatedDevices.length > 0 ? (
                <div className="mt-2 flex flex-wrap items-center gap-2">
                  <Button size="xs" variant="secondary" onClick={() => openDevice(gatedDevices[0].id)}>
                    Open {deviceLabel(gatedDevices[0])}
                  </Button>
                  <span className="text-[11px] text-fg-subtle">
                    {gatedDevices.length === 1 ? "1 device needs Remote input" : `${gatedDevices.length} devices need Remote input`}.
                  </span>
                </div>
              ) : null}
            </Alert>
          ) : (
            <>
              <div className="flex flex-wrap items-end gap-3">
                <Field label="Target device" className="min-w-[240px] flex-1">
                  <DeviceSelect devices={readyDevices} value={selectedId} onChange={setSelectedId} placeholder="Choose an Android device…" />
                </Field>
                {selected && selected.kind !== "android_tv" ? (
                  <Badge tone="info" className="mb-1.5">
                    Not an Android TV · keys still work on Android
                  </Badge>
                ) : null}
              </div>

              {remoteError ? (
                <Alert tone="danger" icon={TriangleExclamationPoint} title="The last key could not be sent">
                  {remoteError}
                </Alert>
              ) : null}

              <div className="grid gap-4 rounded-2xl border border-line bg-surface-2/40 p-3.5 sm:p-4 lg:grid-cols-[auto_minmax(0,1fr)]">
                {/* D-pad */}
                <div className="mx-auto grid w-[232px] grid-cols-3 grid-rows-3 gap-2">
                  <RemoteKeyButton
                    item={keyOf(19)}
                    onPress={(k) => void sendKey(k)}
                    loading={sendingKey === 19}
                    disabled={disabled}
                    compact
                    className="col-start-2 row-start-1 h-12"
                  />
                  <RemoteKeyButton
                    item={keyOf(21)}
                    onPress={(k) => void sendKey(k)}
                    loading={sendingKey === 21}
                    disabled={disabled}
                    compact
                    className="col-start-1 row-start-2 h-12"
                  />
                  <RemoteKeyButton
                    item={keyOf(23)}
                    onPress={(k) => void sendKey(k)}
                    loading={sendingKey === 23}
                    disabled={disabled}
                    variant="primary"
                    className="col-start-2 row-start-2 h-12 rounded-xl px-0 text-sm"
                  />
                  <RemoteKeyButton
                    item={keyOf(22)}
                    onPress={(k) => void sendKey(k)}
                    loading={sendingKey === 22}
                    disabled={disabled}
                    compact
                    className="col-start-3 row-start-2 h-12"
                  />
                  <RemoteKeyButton
                    item={keyOf(20)}
                    onPress={(k) => void sendKey(k)}
                    loading={sendingKey === 20}
                    disabled={disabled}
                    compact
                    className="col-start-2 row-start-3 h-12"
                  />
                </div>

                {/* rockers + system + media */}
                <div className="flex min-w-0 flex-col gap-3">
                  <div>
                    <p className="mb-1.5 text-[10.5px] font-bold uppercase tracking-[0.12em] text-fg-subtle">Volume</p>
                    <div className="grid grid-cols-3 gap-2">
                      {[25, 24, 164].map((code) => (
                        <RemoteKeyButton
                          key={code}
                          item={keyOf(code)}
                          onPress={(k) => void sendKey(k)}
                          loading={sendingKey === code}
                          disabled={disabled}
                          compact
                          className="h-11"
                        />
                      ))}
                    </div>
                  </div>
                  <div>
                    <p className="mb-1.5 text-[10.5px] font-bold uppercase tracking-[0.12em] text-fg-subtle">Channel</p>
                    <div className="grid grid-cols-2 gap-2">
                      {[167, 166].map((code) => (
                        <RemoteKeyButton
                          key={code}
                          item={keyOf(code)}
                          onPress={(k) => void sendKey(k)}
                          loading={sendingKey === code}
                          disabled={disabled}
                          compact
                          className="h-11"
                        />
                      ))}
                    </div>
                  </div>
                  <div>
                    <p className="mb-1.5 text-[10.5px] font-bold uppercase tracking-[0.12em] text-fg-subtle">System</p>
                    <div className="grid grid-cols-3 gap-2 sm:grid-cols-6">
                      {[26, 3, 4, 82, 165, 178].map((code) => (
                        <RemoteKeyButton
                          key={code}
                          item={keyOf(code)}
                          onPress={(k) => void sendKey(k)}
                          loading={sendingKey === code}
                          disabled={disabled}
                          compact
                          variant={code === 26 ? "danger-soft" : "secondary"}
                          className="h-11"
                        />
                      ))}
                    </div>
                  </div>
                </div>
              </div>

              <div>
                <p className="mb-1.5 text-[10.5px] font-bold uppercase tracking-[0.12em] text-fg-subtle">Media playback</p>
                <div className="grid grid-cols-3 gap-2 sm:grid-cols-6">
                  {[88, 89, 85, 87, 90, 86].map((code) => (
                    <RemoteKeyButton
                      key={code}
                      item={keyOf(code)}
                      onPress={(k) => void sendKey(k)}
                      loading={sendingKey === code}
                      disabled={disabled}
                      compact
                      className="h-11"
                    />
                  ))}
                </div>
              </div>

              <HonestNote>
                Key codes are fixed to the supported mirrora set (D-pad, media, volume, channel, power and system keys). Keys that the
                target device does not recognise are reported by ADB as errors; some TV brands ignore certain keys. IR blasters and
                vendor-specific remotes are not supported.
              </HonestNote>
            </>
          )}
        </Card>

        <div className="flex flex-col gap-4">
          {/* ---------------------------------------------------- URL handoff */}
          <Card className="flex flex-col gap-4 p-4 sm:p-5">
            <CardHeader
              icon={Send}
              title="Open a URL on the device"
              description="Sends an Android VIEW intent — the device decides which app opens the link or media."
            />
            {!selected ? (
              <EmptyState
                compact
                icon={Send}
                title="Pick a remote-ready device first"
                description="The URL hand-off uses the same trusted, online, Remote-input-granted target as the remote."
              />
            ) : (
              <>
                <Field label="Media or web URL" hint="Only http:// and https:// URLs are accepted. Opening a URL does not install or launch anything except the handler on the device.">
                  <Input
                    value={url}
                    onChange={(e) => {
                      setUrl(e.target.value);
                      if (urlFeedback) setUrlFeedback(null);
                    }}
                    placeholder="https://example.com/video.mp4"
                    inputMode="url"
                    spellCheck={false}
                  />
                </Field>
                <Field label="MIME type" hint="Tells Android which handler to choose. text/uri-list opens a browser for web links.">
                  <Select value={mime} onChange={(e) => setMime(e.target.value)}>
                    {MIME_OPTIONS.map((m) => (
                      <option key={m.value} value={m.value}>
                        {m.label}
                      </option>
                    ))}
                  </Select>
                </Field>
                {urlFeedback ? (
                  <Alert tone={urlFeedback.kind === "ok" ? "success" : "danger"} icon={urlFeedback.kind === "ok" ? CirclePlay : TriangleExclamationPoint} title={urlFeedback.kind === "ok" ? "Sent to " + deviceLabel(selected) : "URL was not sent"}>
                    {urlFeedback.text}
                  </Alert>
                ) : null}
                <div className="flex items-center gap-2">
                  <Button variant="primary" loading={sendingUrl} disabled={!url.trim()} onClick={() => void sendUrl()}>
                    <Send />
                    Open on {deviceLabel(selected)}
                  </Button>
                </div>
                <HonestNote>
                  This is not Google Cast, AirPlay or DLNA. Nothing is mirrored to the TV and the PC does not stream video — the TV’s own
                  browser or media player fetches the URL directly and must support its format.
                </HonestNote>
              </>
            )}
          </Card>

          {/* ------------------------------------------------- cast discovery */}
          <Card className="flex flex-col gap-3 p-4 sm:p-5">
            <CardHeader
              icon={Tv}
              title="Local cast services (discovery only)"
              description="mDNS scan for Cast, AirPlay and similar advertisements on your network."
              action={
                <Button size="xs" variant="secondary" loading={scanning} onClick={() => void scanServices()}>
                  <RefreshCw />
                  Scan
                </Button>
              }
            />
            <Alert tone="info" icon={Info} title="Discovery does not mean MIRRORA can stream to these devices">
              Google Cast, DLNA and Miracast streaming are <strong>planned, not implemented</strong>. Services found here are listed so you
              know what is on your network; MIRRORA will not pretend to connect to them.
            </Alert>
            {mdns.length === 0 ? (
              <EmptyState
                compact
                icon={Tv}
                title="No cast services scanned yet"
                description="Run a scan to ask the local network which Cast, AirPlay or DLNA services advertise themselves."
              />
            ) : (
              <div className="flex flex-col gap-2">
                {mdns.map((s) => (
                  <div key={`${s.serviceType}-${s.serviceName}`} className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-line bg-surface-2/50 px-3 py-2">
                    <div className="min-w-0">
                      <p className="truncate text-xs font-bold text-fg">{s.serviceName}</p>
                      <p className="truncate text-[11px] text-fg-subtle">
                        {s.serviceType} · {s.address}
                      </p>
                    </div>
                    <Badge tone={s.connectable ? "neutral" : "muted"}>{s.connectable ? "Reachable address" : "Address not usable"}</Badge>
                  </div>
                ))}
              </div>
            )}
          </Card>
        </div>
      </div>

      <Card className="flex flex-col gap-3 p-4 sm:p-5">
        <CardHeader
          icon={Info}
          title="How TV Studio is different"
          description="An honest summary of what this page does and does not do."
        />
        <div className="grid gap-3 text-xs leading-relaxed text-fg-muted md:grid-cols-3">
          <div className="rounded-xl border border-line bg-surface-2/40 p-3">
            <p className="mb-1 flex items-center gap-1.5 font-bold text-fg">
              <StatusDot tone="success" /> Works today
            </p>
            D-pad, media, volume, channel, power and system keys over ADB; URL hand-off through Android intents; discovering local cast
            advertisements.
          </div>
          <div className="rounded-xl border border-line bg-surface-2/40 p-3">
            <p className="mb-1 flex items-center gap-1.5 font-bold text-fg">
              <StatusDot tone="warning" /> Needs setup on the TV
            </p>
            Enable Developer options and USB debugging (or network debugging on Android TV 11+), authorize this PC’s ADB key on the TV, then
            grant Remote input in MIRRORA.
          </div>
          <div className="rounded-xl border border-line bg-surface-2/40 p-3">
            <p className="mb-1 flex items-center gap-1.5 font-bold text-fg">
              <StatusDot tone="neutral" /> Not offered
            </p>
            Google Cast, DLNA, Miracast and mirroring the PC to the TV are planned and shown as such in the Security Center feature
            checklist.
          </div>
        </div>
        {mdns.length > 0 ? (
          <div className="flex flex-wrap gap-2">
            {mdns.slice(0, 3).map((s) => (
              <CopyButton key={s.serviceName} text={s.address} label={`Copy ${s.address}`} variant="secondary" />
            ))}
          </div>
        ) : null}
      </Card>
    </PageBody>
  );
}
