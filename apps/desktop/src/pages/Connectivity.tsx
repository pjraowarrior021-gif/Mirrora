import * as React from "react";
import * as QRCode from "qrcode";
import {
  Antenna,
  ArrowRight,
  CircleCheck,
  CircleX,
  KeyRound,
  Link as LinkIcon,
  Plus,
  Plug,
  QrCode,
  Radar,
  Radio,
  RefreshCw,
  Send,
  ShieldCheck,
  ShieldOff,
  Smartphone,
  TriangleExclamationPoint,
  Unplug,
  Usb,
  Wifi,
} from "lucide-react";
import { api, errorText, onAppEvent } from "@/lib/api";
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
  Separator,
  Spinner,
  StatusDot,
  SupportBadge,
  Tabs,
} from "@/components/ui/primitives";
import { Dialog, ConfirmDialog } from "@/components/ui/dialog";
import { featureLabel } from "@/lib/constants";
import {
  formatDateTime,
  formatFingerprint,
  platformLabel,
  shortFingerprint,
  timeAgo,
} from "@/lib/format";
import { useNow, useRemaining } from "@/lib/hooks";
import { refreshDevices, refreshLink } from "@/lib/actions";
import { cn } from "@/lib/cn";
import type { DiscoveredPeer, MdnsService } from "@/lib/types";

type TabId = "adb" | "link" | "matrix";

export default function ConnectivityPage() {
  const [tab, setTab] = React.useState<TabId>("adb");
  const linkPending = useAppStore((s) => s.link.pendingApprovals.length);
  const linkRunning = useAppStore((s) => s.link.running);

  return (
    <PageBody>
      <PageHeader
        icon={Wifi}
        title="Connectivity"
        description="Bring devices in over ADB (USB or Wi-Fi) and pair MIRRORA peers with an explicit, opt-in TLS listener. Network listeners stay off until you start them."
        actions={
          <Badge tone={linkRunning ? "success" : "neutral"}>
            <StatusDot tone={linkRunning ? "success" : "neutral"} className="size-1.5" />
            Link listener {linkRunning ? "running" : "stopped"}
          </Badge>
        }
      />

      <Tabs
        value={tab}
        onChange={(v) => setTab(v as TabId)}
        items={[
          { id: "adb", label: "ADB & network discovery", icon: Usb },
          { id: "link", label: "MIRRORA Link", icon: Radio, count: linkPending > 0 ? linkPending : undefined },
          { id: "matrix", label: "Transport matrix", icon: ShieldCheck },
        ]}
      />

      {tab === "adb" ? <AdbPanel /> : null}
      {tab === "link" ? <LinkPanel /> : null}
      {tab === "matrix" ? <MatrixPanel /> : null}
    </PageBody>
  );
}

/* ================================================================== ADB */

function AdbPanel() {
  const devices = useAppStore((s) => s.devices);
  const tools = useAppStore((s) => s.tools);
  const adbError = useAppStore((s) => s.adbError);
  const pushToast = useAppStore((s) => s.pushToast);
  const setDevices = useAppStore((s) => s.setDevices);
  const mdns = useAppStore((s) => s.mdnsServices);
  const setMdns = useAppStore((s) => s.setMdns);

  const [address, setAddress] = React.useState("");
  const [pairAddress, setPairAddress] = React.useState("");
  const [pairCode, setPairCode] = React.useState("");
  const [pairing, setPairing] = React.useState(false);
  const [qrInfo, setQrInfo] = React.useState<{ serviceName: string; qrPayload: string; expiresAt: number } | null>(null);
  const [qrDataUrl, setQrDataUrl] = React.useState<string | null>(null);
  const [qrStatus, setQrStatus] = React.useState<{ status: string; message: string } | null>(null);
  const [qrBusy, setQrBusy] = React.useState(false);
  const [connecting, setConnecting] = React.useState(false);
  const [mdnsBusy, setMdnsBusy] = React.useState(false);
  const [mdnsTried, setMdnsTried] = React.useState(false);
  const [tcpipDevice, setTcpipDevice] = React.useState("");
  const [tcpipPort, setTcpipPort] = React.useState("5555");
  const [tcpipBusy, setTcpipBusy] = React.useState(false);
  const [tcpipAck, setTcpipAck] = React.useState(false);
  const [tcpipResult, setTcpipResult] = React.useState<{ device: string; output: string } | null>(null);
  const [busyService, setBusyService] = React.useState<string | null>(null);
  const [refreshing, setRefreshing] = React.useState(false);
  const [disconnecting, setDisconnecting] = React.useState(false);
  const pendingMdns = React.useRef<MdnsService[] | null>(null);

  const androidDevices = devices.filter((d) => d.kind.startsWith("android") || d.serial);
  const wifiDevices = devices.filter((d) => d.transport === "adb_wifi");

  React.useEffect(() => {
    pendingMdns.current = mdns;
  }, [mdns]);

  const loadMdns = async (quiet = false) => {
    setMdnsBusy(true);
    try {
      const list = await api.getMdnsServices();
      setMdns(list);
      setMdnsTried(true);
    } catch (err) {
      if (!quiet) pushToast({ kind: "error", title: "mDNS discovery failed", message: errorText(err) });
    } finally {
      setMdnsBusy(false);
    }
  };

  React.useEffect(() => {
    void loadMdns(true);
    let unlisten: (() => void) | undefined;
    void onAppEvent("adb-qr-status", (ev) => {
      setQrStatus({ status: ev.status, message: ev.message });
      if (ev.status === "connected" || ev.status === "expired" || ev.status === "cancelled") {
        setQrInfo(null);
        setQrDataUrl(null);
      }
      if (ev.status === "connected") {
        void refreshDevices({ quiet: true });
        pushToast({ kind: "success", title: "Phone connected via QR", message: ev.message });
      }
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      if (unlisten) unlisten();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const startQrPair = async () => {
    setQrBusy(true);
    try {
      const info = await api.adbQrPairBegin();
      const url = await QRCode.toDataURL(info.qrPayload, {
        errorCorrectionLevel: "M",
        margin: 1,
        width: 180,
        color: { dark: "#0b0c10", light: "#ffffff" },
      });
      setQrInfo(info);
      setQrDataUrl(url);
      setQrStatus({
        status: "waiting",
        message: "On your phone: Developer options -> Wireless debugging -> Pair device with QR code.",
      });
    } catch (err) {
      pushToast({ kind: "error", title: "Could not start QR pairing", message: errorText(err) });
    } finally {
      setQrBusy(false);
    }
  };

  const cancelQrPair = async () => {
    setQrInfo(null);
    setQrDataUrl(null);
    setQrStatus(null);
    await api.adbQrPairCancel().catch(() => undefined);
  };

  React.useEffect(() => {
    if (!tcpipDevice && androidDevices.length > 0) {
      const preferred = androidDevices.find((d) => d.online) ?? androidDevices[0];
      if (preferred) setTcpipDevice(preferred.id);
    }
  }, [androidDevices, tcpipDevice]);

  const pairWifi = async () => {
    const target = pairAddress.trim();
    const code = pairCode.trim();
    if (!target || !/^\d{6}$/.test(code)) {
      pushToast({ kind: "warning", title: "Enter pairing IP:port and 6-digit code", message: "Open Wireless debugging on your phone, tap Pair device with pairing code." });
      return;
    }
    setPairing(true);
    try {
      const msg = await api.adbPair(target, code);
      pushToast({ kind: "success", title: "Paired securely (TLS)", message: msg || "Now enter the main Wireless debugging IP:port below and tap Connect." });
      setPairCode("");
      await loadMdns(true);
    } catch (err) {
      pushToast({ kind: "error", title: "Pairing failed", message: errorText(err) });
    } finally {
      setPairing(false);
    }
  };

  const connect = async (raw?: string) => {
    const target = (raw ?? address).trim();
    if (!target) {
      pushToast({ kind: "warning", title: "Enter an address", message: "Use the form IP:port, for example 192.168.1.42:5555." });
      return;
    }
    if (!/^[A-Za-z0-9.\-\[\]:_]+$/.test(target)) {
      pushToast({ kind: "error", title: "That doesn't look like an ADB address", message: "Expected host or host:port, for example 192.168.1.42:5555." });
      return;
    }
    setConnecting(true);
    try {
      const list = await api.adbConnect(target);
      setDevices(list);
      pushToast({ kind: "success", title: "ADB connect requested", message: target });
      if (!raw) setAddress("");
    } catch (err) {
      pushToast({ kind: "error", title: "ADB could not connect", message: errorText(err) });
    } finally {
      setConnecting(false);
    }
  };

  const disconnect = async () => {
    const target = address.trim();
    if (!target) {
      pushToast({ kind: "warning", title: "Enter the Wi-Fi address to disconnect", message: "Use the same IP:port you connected with." });
      return;
    }
    setDisconnecting(true);
    try {
      const list = await api.adbDisconnect(target);
      setDevices(list);
      pushToast({ kind: "info", title: "ADB disconnected", message: target });
    } catch (err) {
      pushToast({ kind: "error", title: "ADB could not disconnect", message: errorText(err) });
    } finally {
      setDisconnecting(false);
    }
  };

  const runTcpip = async () => {
    const dev = androidDevices.find((d) => d.id === tcpipDevice);
    if (!dev) return;
    const port = Number(tcpipPort);
    if (!Number.isInteger(port) || port < 1024 || port > 65535) {
      pushToast({ kind: "warning", title: "Choose a valid port", message: "Use a TCP port between 1024 and 65535 (5555 is the Android default)." });
      return;
    }
    setTcpipBusy(true);
    setTcpipResult(null);
    try {
      const output = await api.adbTcpip(dev.id, port);
      setTcpipResult({ device: dev.alias || dev.name, output });
      pushToast({ kind: "success", title: "TCP/IP mode requested", message: `On ${dev.alias || dev.name}. Now connect using the device's Wi-Fi IP and port ${port}.` });
      await refreshDevices({ quiet: true });
    } catch (err) {
      pushToast({ kind: "error", title: "Could not switch to TCP/IP mode", message: errorText(err) });
    } finally {
      setTcpipBusy(false);
    }
  };

  const connectService = async (svc: MdnsService) => {
    const target = svc.address;
    setBusyService(target);
    try {
      const list = await api.adbConnect(target);
      setDevices(list);
      pushToast({ kind: "success", title: "ADB connect requested", message: `${svc.serviceName} · ${target}` });
    } catch (err) {
      pushToast({ kind: "error", title: "ADB could not connect to the discovered service", message: errorText(err) });
    } finally {
      setBusyService(null);
    }
  };

  const doRefresh = async () => {
    setRefreshing(true);
    await refreshDevices({ quiet: true });
    await loadMdns(true);
    setRefreshing(false);
  };

  return (
    <div className="grid gap-4 xl:grid-cols-12">
      <div className="flex flex-col gap-4 xl:col-span-7">
        {adbError ? (
          <Alert tone="warning" icon={TriangleExclamationPoint} title="ADB reported a problem">
            {adbError}
          </Alert>
        ) : null}

        <Card className="p-5">
          <CardHeader
            icon={Wifi}
            title="Connect over Wi-Fi (ADB TCP/IP)"
            description={
              <>
                Android 11+ devices must first be paired once in <strong>Developer options → Wireless debugging → Pair device with pairing code</strong>.
                MIRRORA does not perform that system pairing step for you.
              </>
            }
          />
          <div className="mt-4 flex flex-col gap-3 rounded-xl border border-line bg-surface-2/50 p-4 sm:flex-row sm:items-center sm:justify-between">
            <div className="min-w-0 flex-1">
              <p className="text-sm font-bold text-fg">System Wireless Debugging QR (ADB)</p>
              <p className="mt-1 text-xs text-fg-muted">
                {qrStatus
                  ? qrStatus.message
                  : "Scan in Android Settings → Developer options → Wireless debugging → Pair device with QR code (not the MIRRORA Link scanner)."}
              </p>
              <div className="mt-3 flex flex-wrap gap-2">
                {!qrInfo ? (
                  <Button variant="primary" size="sm" loading={qrBusy} onClick={() => void startQrPair()}>
                    <QrCode />
                    Show QR Code
                  </Button>
                ) : (
                  <Button variant="secondary" size="sm" onClick={() => void cancelQrPair()}>
                    Cancel
                  </Button>
                )}
              </div>
            </div>
            {qrDataUrl ? (
              <img
                src={qrDataUrl}
                alt="Android Wireless Debugging QR code"
                className="size-[164px] shrink-0 rounded-xl border border-line bg-white p-1.5"
              />
            ) : null}
          </div>
          <Separator className="my-4" />
          <div className="flex flex-col gap-2 sm:flex-row">
            <Input
              value={pairAddress}
              onChange={(e) => setPairAddress(e.target.value)}
              placeholder="Pairing IP:port (e.g. 192.168.0.102:37123)"
              aria-label="Wireless debugging pairing address"
              spellCheck={false}
              autoComplete="off"
              className="font-mono"
            />
            <Input
              value={pairCode}
              onChange={(e) => setPairCode(e.target.value.replace(/\D/g, "").slice(0, 6))}
              onKeyDown={(e) => {
                if (e.key === "Enter") void pairWifi();
              }}
              placeholder="6-digit code"
              aria-label="6-digit pairing code"
              inputMode="numeric"
              autoComplete="off"
              className="font-mono sm:w-36"
            />
            <Button variant="primary" loading={pairing} onClick={() => void pairWifi()}>
              <KeyRound />
              Pair (TLS)
            </Button>
          </div>
          <p className="mt-2 text-xs text-fg-muted">
            On Android 11+ (including Android 16): Developer options &rarr; Wireless debugging &rarr; Pair device with pairing code. Encrypted end-to-end with TLS 1.3; pairing codes are never logged.
          </p>
          <Separator className="my-4" />
          <div className="flex flex-col gap-2 sm:flex-row">
            <Input
              value={address}
              onChange={(e) => setAddress(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") void connect();
              }}
              placeholder="192.168.1.42:5555"
              aria-label="Device Wi-Fi address"
              spellCheck={false}
              autoComplete="off"
              className="font-mono"
            />
            <Button variant="primary" loading={connecting} onClick={() => void connect()}>
              <Plug />
              Connect
            </Button>
            <Button variant="secondary" loading={disconnecting} onClick={() => void disconnect()}>
              <Unplug />
              Disconnect
            </Button>
          </div>
          {wifiDevices.length > 0 ? (
            <div className="mt-3 flex flex-wrap gap-1.5">
              {wifiDevices.map((d) => (
                <button
                  key={d.id}
                  type="button"
                  onClick={() => setAddress(d.address ?? d.serial ?? "")}
                  className="focus-ring inline-flex items-center gap-1.5 rounded-lg border border-line bg-surface-2 px-2 py-1 font-mono text-[11px] text-fg-muted transition-colors hover:border-line-strong hover:text-fg"
                  title="Use this address"
                >
                  <StatusDot tone={d.online ? "success" : "neutral"} />
                  {d.address ?? d.serial}
                </button>
              ))}
            </div>
          ) : null}
          <HonestNote className="mt-3">
            Pairing and connect run adb with a validated argument vector (no shell). Pairing codes are never stored or written to the audit log.
          </HonestNote>
        </Card>

        <Card className="p-5">
          <CardHeader
            icon={Smartphone}
            title="Switch a USB device to legacy TCP/IP (unencrypted)"
            description="Restarts adbd in plaintext TCP mode for Android 10 or older. Prefer Android 11+ Wireless Debugging (adb pair) above, which uses TLS 1.3."
          />
          {androidDevices.length === 0 ? (
            <EmptyState
              compact
              className="mt-4"
              icon={Smartphone}
              title="No Android devices attached"
              description="Connect the device over USB with USB debugging enabled and authorize this computer first."
            />
          ) : (
            <>
              <div className="mt-3 rounded-xl border border-warn/30 bg-warn/10 px-3.5 py-2.5 text-[11.5px] leading-relaxed text-warn">
                Security warning: <span className="font-mono">adb tcpip</span> sends screen mirroring, input, and file transfer traffic without encryption over Wi-Fi. Use it only on a trusted private network.
              </div>
              <div className="mt-3 grid gap-2 sm:grid-cols-[1fr_120px_auto]">
                <select
                  value={tcpipDevice}
                  onChange={(e) => setTcpipDevice(e.target.value)}
                  aria-label="Device to switch to TCP/IP"
                  className="h-9 rounded-[10px] border border-line bg-bg-elev px-3 text-sm text-fg outline-none focus:border-primary/60"
                >
                  {androidDevices.map((d) => (
                    <option key={d.id} value={d.id}>
                      {d.alias || d.name} · {d.online ? "online" : d.status} · {d.transport === "adb_wifi" ? "Wi-Fi" : "USB"}
                    </option>
                  ))}
                </select>
                <Input
                  value={tcpipPort}
                  onChange={(e) => setTcpipPort(e.target.value.replace(/[^0-9]/g, "").slice(0, 5))}
                  inputMode="numeric"
                  aria-label="TCP port"
                  placeholder="5555"
                  className="font-mono"
                />
                <Button variant="secondary" loading={tcpipBusy} disabled={!tcpipAck} onClick={() => void runTcpip()}>
                  <Antenna />
                  Enable TCP/IP
                </Button>
              </div>
              <label className="mt-2.5 flex cursor-pointer items-center gap-2 text-[11.5px] text-fg-muted">
                <input
                  type="checkbox"
                  checked={tcpipAck}
                  onChange={(e) => setTcpipAck(e.target.checked)}
                  className="h-3.5 w-3.5 accent-warn"
                />
                I understand legacy TCP/IP ADB is unencrypted and will only use it on a trusted network.
              </label>
              <p className="mt-2 text-[11.5px] leading-relaxed text-fg-muted">
                After switching, unplug USB if you like, find the device's Wi-Fi IP in Android settings, then use Connect above
                with <span className="font-mono">IP:{tcpipPort || "5555"}</span>. Reconnecting over Wi-Fi still requires the
                device to authorize this computer's ADB key.
              </p>
              {tcpipResult ? (
                <div className="mt-3 rounded-xl border border-line bg-bg-elev px-3.5 py-3">
                  <div className="flex items-center justify-between gap-2">
                    <p className="text-xs font-bold text-fg">adb tcpip · {tcpipResult.device}</p>
                    <CopyButton text={tcpipResult.output} label="Copy ADB output" />
                  </div>
                  <pre className="selectable mt-1.5 max-h-32 overflow-auto whitespace-pre-wrap break-all font-mono text-[11.5px] leading-relaxed text-fg-muted">
                    {tcpipResult.output.trim() || "(no output)"}
                  </pre>
                </div>
              ) : null}
            </>
          )}
        </Card>

        <Card className="p-5">
          <CardHeader
            icon={Radar}
            title="mDNS services on this network"
            description="Android wireless debugging and casting services advertised on the local network."
            action={
              <div className="flex items-center gap-1.5">
                <Button variant="ghost" size="xs" loading={mdnsBusy} onClick={() => void loadMdns()}>
                  <RefreshCw />
                  Scan
                </Button>
                <Button variant="ghost" size="xs" loading={refreshing} onClick={() => void doRefresh()}>
                  Refresh devices
                </Button>
              </div>
            }
          />
          <div className="mt-3.5">
            {mdnsBusy && mdns.length === 0 ? (
              <p className="flex items-center gap-2 px-1 py-3 text-xs text-fg-muted">
                <Spinner /> Scanning local network services…
              </p>
            ) : mdns.length === 0 ? (
              <p className="rounded-xl border border-dashed border-line px-3.5 py-3 text-xs leading-relaxed text-fg-muted">
                {mdnsTried ? "No mDNS services were found." : "Scan to look for services."} On phones, enable{" "}
                <strong>Wireless debugging</strong> or cast options; on Windows make sure the network profile is Private and
                mDNS (UDP 5353) is not blocked by the firewall.
              </p>
            ) : (
              <ul className="flex flex-col gap-2">
                {mdns.map((svc) => (
                  <li
                    key={`${svc.serviceName}-${svc.address}-${svc.serviceType}`}
                    className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface-2/40 px-3.5 py-2.5"
                  >
                    <span className="grid size-8 shrink-0 place-items-center rounded-[10px] border border-line bg-surface text-info">
                      <Radar className="size-4" />
                    </span>
                    <div className="min-w-0 flex-1">
                      <p className="truncate text-[13px] font-semibold text-fg">{svc.serviceName}</p>
                      <p className="truncate font-mono text-[11px] text-fg-subtle">
                        {svc.serviceType} · {svc.address}
                      </p>
                    </div>
                    {svc.connectable ? (
                      <Button variant="secondary" size="xs" loading={busyService === svc.address} onClick={() => void connectService(svc)}>
                        <Plug />
                        ADB connect
                      </Button>
                    ) : (
                      <Badge tone="muted">Discovery only</Badge>
                    )}
                  </li>
                ))}
              </ul>
            )}
          </div>
          <HonestNote className="mt-3">
            “ADB connect” is offered only for services whose advertised type is an ADB connect service. Other services (cast,
            DLNA, Miracast) are listed for visibility and are not controlled by MIRRORA in this build.
          </HonestNote>
        </Card>
      </div>

      <div className="flex flex-col gap-4 xl:col-span-5">
        <Card className="p-5">
          <CardHeader icon={Usb} title="Local tools" description="Detected on this computer. Missing tools disable only the features that need them." />
          <ul className="mt-3.5 flex flex-col gap-2">
            {tools.map((t) => (
              <li key={t.name} className="rounded-xl border border-line bg-surface-2/40 px-3.5 py-3">
                <div className="flex items-center justify-between gap-2">
                  <span className="text-[13px] font-bold capitalize text-fg">{t.name}</span>
                  <Badge tone={t.available ? "success" : "warning"}>
                    {t.available ? <CircleCheck /> : <TriangleExclamationPoint />}
                    {t.available ? "Available" : "Not found"}
                  </Badge>
                </div>
                <p className="mt-1 text-[11.5px] leading-relaxed text-fg-muted">{t.purpose}</p>
                <div className="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-[11px] text-fg-subtle">
                  {t.version ? <span className="font-mono">{t.version}</span> : null}
                  {t.path ? (
                    <span className="inline-flex min-w-0 items-center gap-1">
                      <span className="max-w-[220px] truncate font-mono">{t.path}</span>
                      <CopyButton text={t.path} label="Copy tool path" size="icon-xs" />
                    </span>
                  ) : null}
                  <span>{t.license}</span>
                </div>
                {t.note ? <p className="mt-1 text-[11px] leading-relaxed text-fg-subtle">{t.note}</p> : null}
              </li>
            ))}
          </ul>
        </Card>

        <Card className="p-5">
          <CardHeader icon={RefreshCw} title="How discovery works" />
          <ul className="mt-3 flex flex-col gap-2 text-xs leading-relaxed text-fg-muted">
            <li className="flex gap-2">
              <span className="mt-1.5 size-1.5 shrink-0 rounded-full bg-primary" />
              MIRRORA polls ADB for attached devices every 20 seconds (45 seconds in Low-resource mode) and on demand when you
              press Refresh.
            </li>
            <li className="flex gap-2">
              <span className="mt-1.5 size-1.5 shrink-0 rounded-full bg-primary" />
              Device telemetry (battery, screen, storage, ABI) is read from the device itself. If a value cannot be read, the UI
              shows “—” rather than estimating it.
            </li>
            <li className="flex gap-2">
              <span className="mt-1.5 size-1.5 shrink-0 rounded-full bg-primary" />
              An ADB-authorized device becomes <strong className="text-fg">Trusted</strong> as a transport fact, but it receives
              no capabilities until you grant each permission in the device panel.
            </li>
            <li className="flex gap-2">
              <span className="mt-1.5 size-1.5 shrink-0 rounded-full bg-primary" />
              Devices on <span className="font-mono">adb tcpip</span> keep working over Wi-Fi only while the device and this PC
              share a network and the device keeps wireless debugging enabled.
            </li>
          </ul>
        </Card>
      </div>
    </div>
  );
}

/* ================================================================= Link */

function LinkPanel() {
  const link = useAppStore((s) => s.link);
  const identity = useAppStore((s) => s.identity);
  const settings = useAppStore((s) => s.settings);
  const devices = useAppStore((s) => s.devices);
  const setLink = useAppStore((s) => s.setLink);
  const setDevices = useAppStore((s) => s.setDevices);
  const pushToast = useAppStore((s) => s.pushToast);
  const setPage = useAppStore((s) => s.setPage);
  const now = useNow(1000);

  const [starting, setStarting] = React.useState(false);
  const [pairingBusy, setPairingBusy] = React.useState(false);
  const [ttl, setTtl] = React.useState(120);
  const [qr, setQr] = React.useState<string | null>(null);
  const [joinUri, setJoinUri] = React.useState("");
  const [joinHost, setJoinHost] = React.useState("");
  const [joinPort, setJoinPort] = React.useState("7337");
  const [joinCode, setJoinCode] = React.useState("");
  const [joinFp, setJoinFp] = React.useState("");
  const [joinBusy, setJoinBusy] = React.useState(false);
  const [joinError, setJoinError] = React.useState<string | null>(null);
  const [discovering, setDiscovering] = React.useState(false);
  const [peers, setPeers] = React.useState<DiscoveredPeer[] | null>(null);
  const [approvalBusy, setApprovalBusy] = React.useState<string | null>(null);
  const [clipboardSession, setClipboardSession] = React.useState<string | null>(null);
  const [clipboardText, setClipboardText] = React.useState("");
  const [clipboardBusy, setClipboardBusy] = React.useState(false);
  const [closeTarget, setCloseTarget] = React.useState<string | null>(null);
  const [cancelConfirm, setCancelConfirm] = React.useState(false);

  const pairing = link.pairing;
  const remaining = useRemaining(pairing?.expiresAt ?? null, 1000);

  React.useEffect(() => {
    let alive = true;
    if (!pairing) {
      setQr(null);
      return;
    }
    // Wrap in an HTTPS fragment URL so Google Lens and any camera app can scan it.
    // Everything after `#` stays local in the browser and is never sent to GitHub Pages.
    const universalQrUrl = `https://pjraowarrior021-gif.github.io/mirrora/#pair?u=${encodeURIComponent(pairing.uri)}`;
    QRCode.toDataURL(universalQrUrl, {
      errorCorrectionLevel: "M",
      margin: 1,
      width: 440,
      color: { dark: "#0b0d14", light: "#ffffff" },
    })
      .then((url) => {
        if (alive) setQr(url);
      })
      .catch(() => {
        if (alive) setQr(null);
      });
    return () => {
      alive = false;
    };
  }, [pairing?.uri]); // eslint-disable-line react-hooks/exhaustive-deps

  // When the displayed pairing window has expired, reconcile with the backend (lazy expiry).
  React.useEffect(() => {
    if (pairing && remaining <= 0) {
      void refreshLink();
    }
  }, [pairing, remaining]);

  const toggleListener = async () => {
    setStarting(true);
    try {
      const next = link.running ? await api.linkStopServer() : await api.linkStartServer();
      setLink(next);
      pushToast(
        next.running
          ? { kind: "success", title: "Link listener started", message: `TLS 1.3 listener on port ${next.port}. Discovery beacon active on the local network.` }
          : { kind: "info", title: "Link listener stopped", message: "Sessions were closed and discovery stopped." },
      );
      if (!next.running) setPeers(null);
    } catch (err) {
      pushToast({ kind: "error", title: link.running ? "Could not stop the listener" : "Could not start the listener", message: errorText(err) });
    } finally {
      setStarting(false);
    }
  };

  const startListenerAndPair = async () => {
    setStarting(true);
    setPairingBusy(true);
    try {
      const next = await api.linkStartServer();
      setLink(next);
      await api.linkBeginPairing(ttl);
      await refreshLink();
      pushToast({ kind: "success", title: "Link QR ready", message: "Scan this QR code inside the MIRRORA Android app." });
    } catch (err) {
      pushToast({ kind: "error", title: "Could not start Link QR pairing", message: errorText(err) });
    } finally {
      setStarting(false);
      setPairingBusy(false);
    }
  };

  const beginPairing = async () => {
    setPairingBusy(true);
    try {
      await api.linkBeginPairing(ttl);
      await refreshLink();
    } catch (err) {
      pushToast({ kind: "error", title: "Could not open a pairing window", message: errorText(err) });
    } finally {
      setPairingBusy(false);
    }
  };

  const cancelPairing = async () => {
    try {
      await api.linkCancelPairing();
      await refreshLink();
      setCancelConfirm(false);
      pushToast({ kind: "info", title: "Pairing window closed" });
    } catch (err) {
      pushToast({ kind: "error", title: "Could not close the pairing window", message: errorText(err) });
    }
  };

  const discover = async () => {
    setDiscovering(true);
    try {
      const found = await api.linkDiscover();
      setPeers(found);
    } catch (err) {
      pushToast({ kind: "error", title: "Discovery failed", message: errorText(err) });
    } finally {
      setDiscovering(false);
    }
  };

  const join = async (e: React.FormEvent) => {
    e.preventDefault();
    setJoinError(null);
    const uri = joinUri.trim();
    if (!uri && (!joinHost.trim() || !joinCode.trim())) {
      setJoinError("Enter a pairing URI, or a host and the 6-digit code shown on the other device.");
      return;
    }
    if (!uri && !/^\d{6}$/.test(joinCode.trim())) {
      setJoinError("The manual pairing code is exactly 6 digits.");
      return;
    }
    const portNum = Number(joinPort);
    if (!uri && (!Number.isInteger(portNum) || portNum < 1 || portNum > 65535)) {
      setJoinError("Port must be between 1 and 65535.");
      return;
    }
    setJoinBusy(true);
    try {
      const result = await api.linkPair(
        uri
          ? { uri }
          : {
              host: joinHost.trim(),
              port: portNum,
              code: joinCode.trim(),
              expectedFingerprint: joinFp.trim() || null,
            },
      );
      pushToast({ kind: "success", title: "Peer paired securely", message: `${result.device.alias || result.device.name} is now a trusted MIRRORA Link device.` });
      setJoinUri("");
      setJoinCode("");
      setJoinFp("");
      setJoinHost("");
      setDevices(await api.listDevices());
      await refreshLink();
    } catch (err) {
      setJoinError(errorText(err));
    } finally {
      setJoinBusy(false);
    }
  };

  const usePeer = (p: DiscoveredPeer) => {
    setJoinUri("");
    setJoinHost(p.address);
    setJoinPort(String(p.port || 7337));
    setJoinFp(p.fingerprint);
    pushToast({ kind: "info", title: "Peer details filled in", message: "Ask the other device for its 6-digit pairing code, then pair." });
  };

  const respondApproval = async (id: string, approve: boolean) => {
    setApprovalBusy(`${id}:${approve}`);
    try {
      await api.linkRespondApproval(id, approve);
      await refreshLink();
      pushToast(
        approve
          ? { kind: "success", title: "Connection approved" }
          : { kind: "info", title: "Connection denied" },
      );
    } catch (err) {
      pushToast({ kind: "error", title: "Could not respond to the request", message: errorText(err) });
    } finally {
      setApprovalBusy(null);
    }
  };

  const confirmCloseSession = async () => {
    if (!closeTarget) return;
    try {
      await api.linkCloseSession(closeTarget);
      await refreshLink();
      pushToast({ kind: "info", title: "Link session closed" });
    } catch (err) {
      pushToast({ kind: "error", title: "Could not close the session", message: errorText(err) });
    } finally {
      setCloseTarget(null);
    }
  };

  const sendClipboard = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!clipboardSession) return;
    const bytes = new TextEncoder().encode(clipboardText).length;
    if (bytes === 0) {
      pushToast({ kind: "warning", title: "Nothing to send", message: "Type or paste text first." });
      return;
    }
    if (bytes > 65536) {
      pushToast({ kind: "warning", title: "Text is too large", message: `Link clipboard accepts at most 64 KiB (this is ${(bytes / 1024).toFixed(1)} KiB).` });
      return;
    }
    setClipboardBusy(true);
    try {
      await api.linkSendClipboard(clipboardSession, clipboardText);
      pushToast({ kind: "success", title: "Clipboard text sent", message: "The paired device received it as a pending clipboard item." });
      setClipboardSession(null);
      setClipboardText("");
    } catch (err) {
      pushToast({ kind: "error", title: "Clipboard was not sent", message: errorText(err) });
    } finally {
      setClipboardBusy(false);
    }
  };

  const clipboardBlockedReason = !settings.clipboardSyncEnabled
    ? "Global clipboard sync is off in Settings."
    : null;

  return (
    <div className="grid gap-4 xl:grid-cols-12">
      <div className="flex flex-col gap-4 xl:col-span-7">
        {/* Listener */}
        <Card className="p-5">
          <CardHeader
            icon={Radio}
            title="Link listener"
            description="An opt-in TLS 1.3 endpoint for MIRRORA peers on your local network. It is disabled by default and only binds when you start it."
            action={
              <Button
                variant={link.running ? "danger-soft" : "primary"}
                size="sm"
                loading={starting}
                disabled={!link.identityAvailable && !link.running}
                onClick={() => void toggleListener()}
              >
                {link.running ? <Unplug /> : <Plug />}
                {link.running ? "Stop listener" : "Start listener"}
              </Button>
            }
          />

          {!link.identityAvailable ? (
            <Alert tone="danger" className="mt-4" icon={ShieldOff} title="Device identity is unavailable — Link fails closed">
              {link.identityError ?? "MIRRORA could not load or create this device's cryptographic identity in the OS credential store."} The
              listener cannot start until identity storage is available.
            </Alert>
          ) : null}

          <div className="mt-4 grid gap-3 sm:grid-cols-3">
            <LinkStat
              label="State"
              value={link.running ? "Listening" : "Stopped"}
              tone={link.running ? "success" : "neutral"}
              hint={link.running ? (link.discoveryActive ? "Discovery beacon active" : "Discovery inactive") : "No socket is open"}
            />
            <LinkStat label="Port" value={link.running ? String(link.port) : "—"} mono hint="TCP · TLS 1.3 only" />
            <LinkStat
              label="Host addresses"
              value={link.hostAddresses.length > 0 ? link.hostAddresses[0] ?? "—" : "—"}
              mono
              hint={link.hostAddresses.length > 1 ? `+${link.hostAddresses.length - 1} more` : "Local interface IPv4"}
            />
          </div>

          <div className="mt-3 rounded-xl border border-line bg-surface-2/50 px-3.5 py-3">
            <div className="flex items-start justify-between gap-2">
              <div className="min-w-0">
                <p className="text-[10.5px] font-bold uppercase tracking-[0.12em] text-fg-subtle">This device's Link identity</p>
                <p className="mt-1 break-all font-mono text-[11.5px] leading-relaxed text-fg">
                  {link.fingerprint ? formatFingerprint(link.fingerprint) : identity ? formatFingerprint(identity.fingerprint) : "Unavailable"}
                </p>
                <p className="mt-1 text-[11px] text-fg-muted">
                  {link.deviceName || settings.deviceName} · {link.deviceId || identity?.deviceId || "no device id"}
                </p>
              </div>
              {link.fingerprint ? <CopyButton text={link.fingerprint} label="Copy fingerprint" /> : null}
            </div>
          </div>

          {link.hostAddresses.length > 0 ? (
            <div className="mt-2 flex flex-wrap gap-1.5">
              {link.hostAddresses.map((h) => (
                <Badge key={h} tone="neutral" className="font-mono">
                  {h}
                </Badge>
              ))}
            </div>
          ) : null}

          <HonestNote className="mt-3">
            Starting the listener opens one TCP port and broadcasts a small discovery beacon (device id, name, platform, port,
            public-certificate fingerprint) on the local network. Nothing else is shared, and peers still have to pair with a
            one-time code before anything is exchanged.
          </HonestNote>
        </Card>

        {/* Pairing: show our code / QR */}
        <Card className="p-5">
          <CardHeader
            icon={QrCode}
            title="Pair a device with this PC"
            description="MIRRORA shows a single-use QR code and a 6-digit code. The other device proves knowledge of the code, and both sides pin each other's certificate fingerprint."
          />
          {!link.running ? (
            <div className="mt-4 flex flex-col gap-3">
              <Alert tone="info" icon={TriangleExclamationPoint} title="Start the Link listener to show your QR code">
                Pairing windows are only open while the TLS 1.3 listener is running, so nothing is exposed when it is stopped.
              </Alert>
              <div>
                <Button
                  variant="primary"
                  size="sm"
                  loading={starting || pairingBusy}
                  disabled={!link.identityAvailable}
                  onClick={() => void startListenerAndPair()}
                >
                  <QrCode />
                  Start listener &amp; show Link QR
                </Button>
              </div>
            </div>
          ) : pairing ? (
            <div className="mt-4 grid gap-4 sm:grid-cols-[200px_1fr]">
              <div className="flex flex-col items-center gap-2">
                <div className="relative grid aspect-square w-full max-w-[200px] place-items-center overflow-hidden rounded-2xl border border-line bg-white p-2">
                  {qr ? (
                    <img src={qr} alt="Pairing QR code" className="size-full rounded-lg" />
                  ) : (
                    <Spinner className="text-slate-700" />
                  )}
                  {remaining <= 0 ? (
                    <div className="absolute inset-0 grid place-items-center bg-bg/85 text-center backdrop-blur-sm">
                      <div>
                        <p className="text-sm font-bold text-fg">Pairing window expired</p>
                        <p className="mt-1 text-[11px] text-fg-muted">Open a new one to try again.</p>
                      </div>
                    </div>
                  ) : null}
                </div>
                <p className="text-[11px] text-fg-subtle">Scan on the other device, or enter the code</p>
              </div>

              <div className="flex flex-col gap-3">
                <div className="rounded-xl border border-line bg-surface-2/50 px-4 py-3 text-center">
                  <p className="text-[10.5px] font-bold uppercase tracking-[0.14em] text-fg-subtle">One-time pairing code</p>
                  <p className="mt-1 font-mono text-[34px] font-extrabold leading-none tracking-[0.28em] text-fg" aria-label={`Pairing code ${pairing.code.split("").join(" ")}`}>
                    {pairing.code}
                  </p>
                  <div className="mt-2 flex items-center justify-center gap-2 text-xs text-fg-muted">
                    <StatusDot tone={remaining > 0 ? "success" : "danger"} pulse={remaining > 0} />
                    {remaining > 0 ? `Expires in ${remaining}s` : "Expired"}
                    <CopyButton text={pairing.code} label="Copy code" />
                  </div>
                </div>

                <div className="grid gap-1.5 text-[11.5px] text-fg-muted">
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-fg-subtle">Host</span>
                    <span className="font-mono text-fg">
                      {pairing.host}:{pairing.port}
                    </span>
                  </div>
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-fg-subtle">Fingerprint to compare</span>
                    <span className="flex items-center gap-1 font-mono text-fg">
                      {shortFingerprint(pairing.fingerprint)}
                      <CopyButton text={pairing.fingerprint} label="Copy pairing fingerprint" size="icon-xs" />
                    </span>
                  </div>
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-fg-subtle">Opens</span>
                    <span className="font-mono text-fg">{formatDateTime(pairing.expiresAt)}</span>
                  </div>
                </div>

                <div className="flex flex-wrap gap-2">
                  <Button variant="secondary" size="sm" loading={pairingBusy} disabled={remaining <= 0} onClick={() => void beginPairing()}>
                    <RefreshCw />
                    New code
                  </Button>
                  <Button variant="ghost" size="sm" onClick={() => setCancelConfirm(true)}>
                    <CircleX />
                    Close window
                  </Button>
                  <CopyButton text={pairing.uri} label="Copy pairing URI" />
                </div>
              </div>
            </div>
          ) : (
            <div className="mt-4 flex flex-wrap items-end gap-3">
              <Field label="Pairing window length" className="w-44">
                <select
                  value={ttl}
                  onChange={(e) => setTtl(Number(e.target.value))}
                  className="h-9 w-full rounded-[10px] border border-line bg-bg-elev px-3 text-sm text-fg outline-none focus:border-primary/60"
                >
                  <option value={60}>60 seconds</option>
                  <option value={120}>2 minutes</option>
                  <option value={300}>5 minutes</option>
                </select>
              </Field>
              <Button variant="primary" loading={pairingBusy} onClick={() => void beginPairing()}>
                <Plus />
                Create pairing window
              </Button>
              <p className="w-full text-[11.5px] leading-relaxed text-fg-muted">
                Only one window is open at a time. It closes after a successful pairing, when you close it, or after 5 failed
                attempts within two minutes (which also locks pairing for five minutes).
              </p>
            </div>
          )}
        </Card>

        {/* Join a peer */}
        <Card className="p-5">
          <CardHeader
            icon={KeyRound}
            title="Pair with another MIRRORA device"
            description="Enter the pairing details shown on the other device. Make sure the fingerprint on both screens matches before you confirm."
          />
          <form onSubmit={join} className="mt-4 flex flex-col gap-3">
            <Field
              label="Pairing URI (from QR code)"
              hint="Optional. If you paste a mirrora://pair URI, host, port, code and fingerprint are taken from it."
              htmlFor="join-uri"
            >
              <Input
                id="join-uri"
                value={joinUri}
                onChange={(e) => setJoinUri(e.target.value)}
                placeholder="mirrora://pair?..."
                spellCheck={false}
                autoComplete="off"
                className="font-mono text-xs"
              />
            </Field>

            <div className="flex items-center gap-3">
              <span className="h-px flex-1 bg-line" />
              <span className="text-[10.5px] font-bold uppercase tracking-[0.14em] text-fg-subtle">or enter manually</span>
              <span className="h-px flex-1 bg-line" />
            </div>

            <div className="grid gap-3 sm:grid-cols-[1fr_110px_130px]">
              <Field label="Host" htmlFor="join-host">
                <Input
                  id="join-host"
                  value={joinHost}
                  onChange={(e) => setJoinHost(e.target.value)}
                  placeholder="192.168.1.20"
                  spellCheck={false}
                  autoComplete="off"
                  disabled={!!joinUri.trim()}
                  className="font-mono"
                />
              </Field>
              <Field label="Port" htmlFor="join-port">
                <Input
                  id="join-port"
                  value={joinPort}
                  onChange={(e) => setJoinPort(e.target.value.replace(/[^0-9]/g, "").slice(0, 5))}
                  inputMode="numeric"
                  disabled={!!joinUri.trim()}
                  className="font-mono"
                />
              </Field>
              <Field label="6-digit code" htmlFor="join-code">
                <Input
                  id="join-code"
                  value={joinCode}
                  onChange={(e) => setJoinCode(e.target.value.replace(/\D/g, "").slice(0, 6))}
                  placeholder="000000"
                  inputMode="numeric"
                  autoComplete="one-time-code"
                  disabled={!!joinUri.trim()}
                  className="text-center font-mono tracking-[0.3em]"
                />
              </Field>
            </div>

            <Field
              label="Expected fingerprint (optional)"
              hint="Pin the peer's certificate fingerprint out-of-band. If provided, a mismatching peer is refused even with a valid code."
              htmlFor="join-fp"
            >
              <Input
                id="join-fp"
                value={joinFp}
                onChange={(e) => setJoinFp(e.target.value)}
                placeholder="AB12 CD34 …"
                spellCheck={false}
                autoComplete="off"
                className="font-mono text-xs"
              />
            </Field>

            {joinError ? (
              <Alert tone="danger" icon={TriangleExclamationPoint} title="Pairing failed">
                {joinError}
              </Alert>
            ) : null}

            <div className="flex flex-wrap items-center gap-2">
              <Button type="submit" variant="primary" loading={joinBusy}>
                <LinkIcon />
                Pair device
              </Button>
              <Button variant="secondary" loading={discovering} disabled={!link.running} onClick={() => void discover()}>
                <Radar />
                Discover peers
              </Button>
              {!link.running ? <span className="text-[11.5px] text-fg-subtle">Discovery needs your listener running; direct pairing by address works without it.</span> : null}
            </div>
          </form>

          {peers !== null ? (
            <div className="mt-4">
              <p className="mb-2 text-[10.5px] font-bold uppercase tracking-[0.12em] text-fg-subtle">
                Peers that answered the discovery beacon
              </p>
              {peers.length === 0 ? (
                <p className="rounded-xl border border-dashed border-line px-3.5 py-3 text-xs leading-relaxed text-fg-muted">
                  No peer answered. Make sure the other device has its Link listener running, is on the same local network, and
                  that Windows Firewall allows MIRRORA discovery (UDP).
                </p>
              ) : (
                <ul className="flex flex-col gap-2">
                  {peers.map((p) => (
                    <li key={p.deviceId} className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface-2/40 px-3.5 py-2.5">
                      <span className="grid size-8 shrink-0 place-items-center rounded-[10px] border border-line bg-surface text-accent">
                        <Radio className="size-4" />
                      </span>
                      <div className="min-w-0 flex-1">
                        <p className="truncate text-[13px] font-semibold text-fg">{p.name}</p>
                        <p className="truncate font-mono text-[11px] text-fg-subtle">
                          {platformLabel(p.platform)} · {p.address}:{p.port} · {shortFingerprint(p.fingerprint)}
                        </p>
                      </div>
                      <Button variant="secondary" size="xs" onClick={() => usePeer(p)}>
                        Use details
                      </Button>
                    </li>
                  ))}
                </ul>
              )}
            </div>
          ) : null}

          <HonestNote className="mt-3">
            {settings.requireConnectionApproval
              ? "Connection approval is on: when a paired peer reconnects, you must approve the session before any data flows."
              : "Connection approval is off in Settings: paired peers that connect are accepted automatically. You can require approval in Settings → Security."}
          </HonestNote>
        </Card>
      </div>

      <div className="flex flex-col gap-4 xl:col-span-5">
        {/* Pending approvals */}
        <Card className="p-5">
          <CardHeader
            icon={ShieldCheck}
            title="Pending connection approvals"
            description="Paired peers asking to open a session. Nothing is exchanged until you approve."
            action={<Badge tone={link.pendingApprovals.length > 0 ? "warning" : "muted"}>{link.pendingApprovals.length} waiting</Badge>}
          />
          <div className="mt-3.5">
            {link.pendingApprovals.length === 0 ? (
              <p className="rounded-xl border border-dashed border-line px-3.5 py-3 text-xs leading-relaxed text-fg-muted">
                No peer is waiting for approval right now.
              </p>
            ) : (
              <ul className="flex flex-col gap-2">
                {link.pendingApprovals.map((a) => (
                  <ApprovalRow
                    key={a.id}
                    name={a.deviceName}
                    platform={a.platform}
                    fingerprint={a.fingerprint}
                    requestedAt={a.requestedAt}
                    expiresAt={a.expiresAt}
                    now={now}
                    busy={approvalBusy}
                    onRespond={(approve) => void respondApproval(a.id, approve)}
                  />
                ))}
              </ul>
            )}
          </div>
        </Card>

        {/* Sessions */}
        <Card className="p-5">
          <CardHeader
            icon={LinkIcon}
            title="Active Link sessions"
            description="Encrypted peer sessions. In this build Link carries clipboard exchange only."
            action={<Badge tone={link.sessions.length > 0 ? "success" : "muted"}>{link.sessions.length} open</Badge>}
          />
          <div className="mt-3.5">
            {link.sessions.length === 0 ? (
              <p className="rounded-xl border border-dashed border-line px-3.5 py-3 text-xs leading-relaxed text-fg-muted">
                No Link sessions are open. Pair a device above, or wait for a paired peer to connect while your listener is running.
              </p>
            ) : (
              <ul className="flex flex-col gap-2">
                {link.sessions.map((s) => {
                  const device = devices.find((d) => d.id === s.deviceId);
                  const clipboardAllowed =
                    !!device &&
                    device.permissions.some((p) => p.permission === "clipboard" && (p.expiresAt === null || p.expiresAt > now)) &&
                    device.clipboardSync;
                  return (
                    <li key={s.id} className="rounded-xl border border-line bg-surface-2/40 px-3.5 py-3">
                      <div className="flex items-start justify-between gap-2">
                        <div className="min-w-0">
                          <p className="truncate text-[13px] font-bold text-fg">{s.deviceName}</p>
                          <p className="mt-0.5 text-[11.5px] text-fg-muted">
                            {s.direction === "incoming" ? "Incoming" : "Outgoing"} · {platformLabel(s.platform)} · since {formatDateTime(s.establishedAt)}
                          </p>
                          <p className="mt-0.5 font-mono text-[11px] text-fg-subtle">{shortFingerprint(s.fingerprint)}</p>
                        </div>
                        <Badge tone="success">
                          <StatusDot tone="success" className="size-1.5" />
                          TLS 1.3
                        </Badge>
                      </div>
                      <div className="mt-2.5 flex flex-wrap items-center gap-2">
                        <Button
                          variant="secondary"
                          size="xs"
                          disabled={!clipboardAllowed || !!clipboardBlockedReason}
                          title={
                            clipboardBlockedReason
                              ? clipboardBlockedReason
                              : !clipboardAllowed
                                ? "Grant the device's Clipboard permission and enable its clipboard sync flag first"
                                : "Send clipboard text"
                          }
                          onClick={() => {
                            setClipboardText("");
                            setClipboardSession(s.id);
                          }}
                        >
                          <Send />
                          Send clipboard
                        </Button>
                        <Button variant="danger-soft" size="xs" onClick={() => setCloseTarget(s.id)}>
                          <CircleX />
                          Close session
                        </Button>
                        {!clipboardAllowed || clipboardBlockedReason ? (
                          <span className="text-[11px] leading-relaxed text-fg-subtle">
                            {clipboardBlockedReason ?? "Clipboard permission is not granted for this device."}
                          </span>
                        ) : null}
                      </div>
                    </li>
                  );
                })}
              </ul>
            )}
          </div>
          <HonestNote className="mt-3">
            Remote screen, file transfer and input over MIRRORA Link are not implemented in this build. Those capabilities are
            marked <strong>Planned</strong> in the transport matrix, and the backend refuses Link file operations instead of
            pretending they work.
          </HonestNote>
          {!settings.clipboardSyncEnabled ? (
            <button
              type="button"
              onClick={() => setPage("settings")}
              className="mt-2 inline-flex items-center gap-1 text-xs font-semibold text-primary-strong hover:underline"
            >
              Enable clipboard sync in Settings <ArrowRight className="size-3.5" />
            </button>
          ) : null}
        </Card>

        <Card className="p-5">
          <CardHeader icon={ShieldCheck} title="What MIRRORA Link protects against" />
          <ul className="mt-3 flex flex-col gap-2 text-xs leading-relaxed text-fg-muted">
            <li className="flex gap-2">
              <span className="mt-1.5 size-1.5 shrink-0 rounded-full bg-success" />
              Each desktop has a self-signed certificate identity (ECDSA P-256) whose private key lives in Windows Credential
              Manager and never touches the MIRRORA database or logs.
            </li>
            <li className="flex gap-2">
              <span className="mt-1.5 size-1.5 shrink-0 rounded-full bg-success" />
              Unknown peers cannot complete a TLS handshake. Pairing uses a 256-bit one-time token inside the QR code (or a
              6-digit manual code) and refuses mismatching pinned fingerprints.
            </li>
            <li className="flex gap-2">
              <span className="mt-1.5 size-1.5 shrink-0 rounded-full bg-success" />
              Five failed pairing attempts in two minutes lock pairing for five minutes. Codes, tokens and clipboard contents are
              never written to the audit log.
            </li>
            <li className="flex gap-2">
              <span className="mt-1.5 size-1.5 shrink-0 rounded-full bg-warning" />
              Out of scope: a compromised Windows account, malware on either device, or an attacker who can read the QR code
              while the window is open.
            </li>
          </ul>
        </Card>
      </div>

      {/* Send clipboard dialog */}
      <Dialog
        open={!!clipboardSession}
        onClose={() => {
          if (!clipboardBusy) setClipboardSession(null);
        }}
        title="Send clipboard text over Link"
        description="The text is encrypted in transit and delivered as a pending clipboard item. It is never copied to the remote clipboard automatically."
        icon={<Send className="size-4" />}
        size="md"
        dismissible={!clipboardBusy}
        footer={
          <>
            <Button variant="ghost" size="sm" disabled={clipboardBusy} onClick={() => setClipboardSession(null)}>
              Cancel
            </Button>
            <Button variant="primary" size="sm" loading={clipboardBusy} onClick={(e) => void sendClipboard(e)}>
              <Send />
              Send text
            </Button>
          </>
        }
      >
        <form onSubmit={sendClipboard} className="flex flex-col gap-2">
          <Field
            label="Clipboard text"
            hint={`${new TextEncoder().encode(clipboardText).length} / 65536 bytes · plain text only, no files or images`}
            htmlFor="link-clipboard-text"
          >
            <textarea
              id="link-clipboard-text"
              value={clipboardText}
              onChange={(e) => setClipboardText(e.target.value)}
              rows={6}
              placeholder="Paste or type text to send…"
              className="w-full rounded-[10px] border border-line bg-bg-elev px-3 py-2 text-sm leading-relaxed text-fg outline-none placeholder:text-fg-subtle focus:border-primary/60 focus:ring-2 focus:ring-primary/25"
            />
          </Field>
          <p className="text-[11.5px] leading-relaxed text-fg-subtle">
            Sending is recorded in the audit log by size and session only — the text itself is not logged.
          </p>
        </form>
      </Dialog>

      <ConfirmDialog
        open={cancelConfirm}
        onClose={() => setCancelConfirm(false)}
        onConfirm={cancelPairing}
        tone="danger"
        icon={<CircleX className="size-4" />}
        title="Close the pairing window?"
        confirmLabel="Close window"
        cancelLabel="Keep it open"
      >
        <p className="text-[13px] leading-relaxed text-fg-muted">
          The current code and QR code stop working immediately. You can open a new pairing window afterwards.
        </p>
      </ConfirmDialog>

      <ConfirmDialog
        open={!!closeTarget}
        onClose={() => setCloseTarget(null)}
        onConfirm={confirmCloseSession}
        tone="danger"
        icon={<CircleX className="size-4" />}
        title="Close this Link session?"
        confirmLabel="Close session"
      >
        <p className="text-[13px] leading-relaxed text-fg-muted">
          The encrypted connection ends now. The peer stays trusted and can reconnect, subject to your connection approval
          setting.
        </p>
      </ConfirmDialog>
    </div>
  );
}

function LinkStat({
  label,
  value,
  hint,
  tone,
  mono,
}: {
  label: string;
  value: string;
  hint?: string;
  tone?: "success" | "neutral";
  mono?: boolean;
}) {
  return (
    <div className="rounded-xl border border-line bg-surface-2/40 px-3.5 py-3">
      <p className="text-[10.5px] font-bold uppercase tracking-[0.12em] text-fg-subtle">{label}</p>
      <p className={cn("mt-1 flex items-center gap-1.5 truncate text-[15px] font-extrabold text-fg", mono && "font-mono text-[13px]")}>
        {tone ? <StatusDot tone={tone} pulse={tone === "success"} /> : null}
        {value}
      </p>
      {hint ? <p className="mt-0.5 truncate text-[11px] text-fg-muted">{hint}</p> : null}
    </div>
  );
}

function ApprovalRow({
  name,
  platform,
  fingerprint,
  requestedAt,
  expiresAt,
  now,
  busy,
  onRespond,
}: {
  name: string;
  platform: string;
  fingerprint: string;
  requestedAt: number;
  expiresAt: number;
  now: number;
  busy: string | null;
  onRespond: (approve: boolean) => void;
}) {
  const expired = expiresAt <= now;
  return (
    <li className="rounded-xl border border-warning/30 bg-warning-soft/40 px-3.5 py-3">
      <div className="flex items-start justify-between gap-2">
        <div className="min-w-0">
          <p className="truncate text-[13px] font-bold text-fg">{name}</p>
          <p className="mt-0.5 text-[11.5px] text-fg-muted">
            {platformLabel(platform)} · asked {timeAgo(requestedAt, now)}
          </p>
          <p className="mt-0.5 break-all font-mono text-[11px] text-fg-subtle">{shortFingerprint(fingerprint)}</p>
        </div>
        <Badge tone={expired ? "muted" : "warning"}>
          {expired ? "Expired" : `${Math.max(0, Math.ceil((expiresAt - now) / 1000))}s left`}
        </Badge>
      </div>
      <p className="mt-2 text-[11.5px] leading-relaxed text-fg-muted">
        Compare this fingerprint with the one shown on the other device before approving.
      </p>
      <div className="mt-2.5 flex items-center gap-2">
        <Button
          variant="primary"
          size="xs"
          disabled={expired || !!busy}
          loading={busy === `${expiresAt}:true` || busy?.endsWith(":true") === true}
          onClick={() => onRespond(true)}
        >
          <CircleCheck />
          Approve
        </Button>
        <Button variant="danger-soft" size="xs" disabled={expired || !!busy} onClick={() => onRespond(false)}>
          <CircleX />
          Deny
        </Button>
      </div>
    </li>
  );
}

/* =============================================================== Matrix */

function MatrixPanel() {
  const matrix = useAppStore((s) => s.connectionMatrix);
  const features = useAppStore((s) => s.featureChecklist);
  const settings = useAppStore((s) => s.settings);
  const setPage = useAppStore((s) => s.setPage);

  const entries = React.useMemo(() => Object.entries(features), [features]);
  const available = entries.filter(([, v]) => v === "supported" || v === "partial");
  const rest = entries.filter(([, v]) => v !== "supported" && v !== "partial");

  return (
    <div className="flex flex-col gap-4">
      <Alert tone="info" icon={ShieldCheck} title="This matrix is generated by the Rust core at runtime">
        It reports what this build actually implements. “Planned” and “Unsupported” rows are not hidden — MIRRORA would rather
        be honest about gaps than fake a feature.
      </Alert>

      <Card className="overflow-hidden">
        <div className="p-5 pb-3">
          <CardHeader
            icon={ShieldCheck}
            title="Transport combinations"
            description="How each device-to-device scenario is handled today."
          />
        </div>
        <div className="overflow-x-auto">
          <table className="w-full min-w-[720px] border-collapse text-left text-[12.5px]">
            <thead>
              <tr className="border-y border-line bg-surface-2/50 text-[10.5px] font-bold uppercase tracking-[0.12em] text-fg-subtle">
                <th className="px-5 py-2.5">Combination</th>
                <th className="px-3 py-2.5">Primary transport</th>
                <th className="px-3 py-2.5">Adapter</th>
                <th className="px-3 py-2.5">Status</th>
                <th className="px-5 py-2.5">Notes</th>
              </tr>
            </thead>
            <tbody>
              {matrix.map((row, i) => (
                <tr key={`${row.combination}-${i}`} className={cn("border-b border-line last:border-b-0", i % 2 === 1 && "bg-surface-2/20")}>
                  <td className="px-5 py-3 font-semibold text-fg">{row.combination}</td>
                  <td className="px-3 py-3 text-fg-muted">{row.primary}</td>
                  <td className="px-3 py-3 font-mono text-[11.5px] text-fg-muted">{row.adapter}</td>
                  <td className="px-3 py-3">
                    <SupportBadge status={row.status} />
                  </td>
                  <td className="max-w-[320px] px-5 py-3 text-[12px] leading-relaxed text-fg-muted">{row.note}</td>
                </tr>
              ))}
              {matrix.length === 0 ? (
                <tr>
                  <td colSpan={5} className="px-5 py-8 text-center text-xs text-fg-muted">
                    The core did not return a capability matrix.
                  </td>
                </tr>
              ) : null}
            </tbody>
          </table>
        </div>
      </Card>

      <div className="grid gap-4 lg:grid-cols-2">
        <Card className="p-5">
          <CardHeader icon={CircleCheck} title="Implemented in this build" description="Supported or partially supported, with limits stated in the app." />
          <ul className="mt-3.5 grid gap-1.5 sm:grid-cols-2">
            {available.map(([key, status]) => (
              <li key={key} className="flex items-center justify-between gap-2 rounded-lg border border-line bg-surface-2/40 px-3 py-2">
                <span className="truncate text-xs font-semibold text-fg">{featureLabel(key)}</span>
                <SupportBadge status={status} />
              </li>
            ))}
            {available.length === 0 ? <li className="text-xs text-fg-muted">No feature flags were reported.</li> : null}
          </ul>
        </Card>

        <Card className="p-5">
          <CardHeader icon={TriangleExclamationPoint} title="Not available yet" description="Honest list of planned or unsupported capabilities." />
          <ul className="mt-3.5 flex flex-col gap-1.5">
            {rest.map(([key, status]) => (
              <li key={key} className="flex items-center justify-between gap-2 rounded-lg border border-line bg-surface-2/30 px-3 py-2">
                <span className="truncate text-xs font-semibold text-fg-muted">{featureLabel(key)}</span>
                <SupportBadge status={status} />
              </li>
            ))}
            {rest.length === 0 ? <li className="text-xs text-fg-muted">Everything reported is at least partially supported.</li> : null}
          </ul>
          <Separator className="my-4" />
          <p className="text-[11.5px] leading-relaxed text-fg-subtle">
            Want the full list with descriptions and limitations?{" "}
            <button type="button" onClick={() => setPage("security")} className="font-semibold text-primary-strong hover:underline">
              Open Security Center → Support
            </button>
            . Low-resource mode is {settings.lowResourceMode ? "on" : "off"}; it slows background ADB polling to save CPU on older
            laptops.
          </p>
        </Card>
      </div>
    </div>
  );
}
