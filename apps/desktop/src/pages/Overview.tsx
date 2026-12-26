import * as React from "react";
import {
  Activity,
  ArrowDown,
  ArrowRight,
  ArrowUp,
  ArrowUpFromLine,
  ClipboardList,
  Eye,
  EyeOff,
  FolderOpen,
  GripVertical,
  LayoutDashboard,
  MonitorPlay,
  Radio,
  RefreshCw,
  ShieldCheck,
  Siren,
  SlidersHorizontal,
  Smartphone,
  TriangleExclamationPoint,
  Workflow,
} from "lucide-react";
import { useAppStore } from "@/store/app";
import { PageBody, PageHeader } from "@/components/layout/PageHeader";
import { Button } from "@/components/ui/button";
import {
  Badge,
  Card,
  CardHeader,
  DeviceAvatar,
  EmptyState,
  HonestNote,
  Progress,
  StatusDot,
} from "@/components/ui/primitives";
import { Dialog } from "@/components/ui/dialog";
import { DASHBOARD_WIDGETS, type DashboardWidgetId } from "@/lib/constants";
import { moveWidget, normalizeLayout, orderedVisibleWidgets, toggleHidden, widgetLabel } from "@/lib/dashboard";
import { basename, formatBytes, formatDateTime, percent, timeAgo } from "@/lib/format";
import { useNow } from "@/lib/hooks";
import { engagePrivacyLock, refreshDevices } from "@/lib/actions";
import { cn } from "@/lib/cn";
import type { AuditEntry } from "@/lib/types";

const SPANS: Record<DashboardWidgetId, string> = {
  "quick-actions": "lg:col-span-12",
  ecosystem: "lg:col-span-7",
  devices: "lg:col-span-5",
  "active-work": "lg:col-span-7",
  transfers: "lg:col-span-5",
  automation: "lg:col-span-5",
  activity: "lg:col-span-7",
};

export default function OverviewPage() {
  const ready = useAppStore((s) => s.ready);
  const bootError = useAppStore((s) => s.bootError);
  const booting = useAppStore((s) => s.booting);
  const bootstrap = useAppStore((s) => s.bootstrap);
  const settings = useAppStore((s) => s.settings);
  const setPage = useAppStore((s) => s.setPage);
  const [customizing, setCustomizing] = React.useState(false);
  const [refreshing, setRefreshing] = React.useState(false);
  const [showFullDashboard, setShowFullDashboard] = React.useState(false);

  const widgets = React.useMemo(() => orderedVisibleWidgets(settings), [settings]);

  if (bootError && !ready) {
    return (
      <PageBody>
        <PageHeader icon={LayoutDashboard} title="Overview" description="Your devices. One connected ecosystem." />
        <EmptyState
          icon={TriangleExclamationPoint}
          title="MIRRORA could not start its local engine"
          description={bootError}
          action={
            <Button variant="primary" loading={booting} onClick={() => void bootstrap()}>
              Try again
            </Button>
          }
        />
      </PageBody>
    );
  }

  return (
    <PageBody>
      <PageHeader
        icon={Smartphone}
        title="Connect & Mirror"
        description="Plug in your phone over USB or Wi-Fi and start mirroring in one tap."
        actions={
          <Button
            variant="secondary"
            size="sm"
            loading={refreshing}
            onClick={async () => {
              setRefreshing(true);
              await refreshDevices({ quiet: true });
              setRefreshing(false);
            }}
          >
            <RefreshCw />
            Refresh
          </Button>
        }
      />

      <OneTapHero onNavigate={setPage} />

      <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
        <Button variant="ghost" size="sm" onClick={() => setShowFullDashboard((v) => !v)}>
          {showFullDashboard ? <EyeOff /> : <Eye />}
          {showFullDashboard ? "Hide full dashboard" : "Show full dashboard"}
        </Button>
        {showFullDashboard ? (
          <Button variant="secondary" size="sm" onClick={() => setCustomizing(true)}>
            <SlidersHorizontal />
            Customise
          </Button>
        ) : null}
      </div>

      {showFullDashboard ? (
        <div className="grid grid-cols-1 gap-4 lg:grid-cols-12">
          {widgets.map((id) => (
            <div key={id} className={cn("col-span-1 animate-rise", SPANS[id])}>
              {id === "quick-actions" ? <QuickActions onNavigate={setPage} /> : null}
              {id === "ecosystem" ? <EcosystemWidget /> : null}
              {id === "devices" ? <DevicesWidget onNavigate={setPage} /> : null}
              {id === "active-work" ? <ActiveWorkWidget onNavigate={setPage} /> : null}
              {id === "transfers" ? <TransfersWidget onNavigate={setPage} /> : null}
              {id === "automation" ? <AutomationWidget onNavigate={setPage} /> : null}
              {id === "activity" ? <ActivityWidget onNavigate={setPage} /> : null}
            </div>
          ))}
        </div>
      ) : null}

      <CustomizeDialog open={customizing} onClose={() => setCustomizing(false)} />
    </PageBody>
  );
}

/* ------------------------------------------------------------ One-Tap Hero */

const ONE_TAP_PERMS = [
  { id: "screen_view", label: "Screen viewing", note: "Live mirror & screenshots" },
  { id: "remote_input", label: "Remote input", note: "Mouse & keyboard control" },
  { id: "audio", label: "Audio", note: "Forward phone audio (Android 11+)" },
  { id: "file_access", label: "File access", note: "Two-way file transfers" },
] as const;

function OneTapHero({ onNavigate }: { onNavigate: (p: "mirror" | "files" | "connectivity" | "security") => void }) {
  const devices = useAppStore((s) => s.devices);
  const mirrors = useAppStore((s) => s.mirrors);
  const settings = useAppStore((s) => s.settings);
  const setDevices = useAppStore((s) => s.setDevices);
  const pushToast = useAppStore((s) => s.pushToast);

  const [confirmOpen, setConfirmOpen] = React.useState(false);
  const [busy, setBusy] = React.useState(false);

  // Pick the best online Android device first, otherwise first Android device.
  const target = React.useMemo(() => {
    const androidOnline = devices.find((d) => d.online && d.serial && d.kind.startsWith("android_"));
    if (androidOnline) return androidOnline;
    const anyOnline = devices.find((d) => d.online && d.serial);
    if (anyOnline) return anyOnline;
    return devices[0] ?? null;
  }, [devices]);

  const activeMirror = target ? mirrors.find((m) => m.deviceId === target.id) ?? null : null;
  const now = Date.now();
  const grantedSet = React.useMemo(() => {
    const s = new Set<string>();
    if (!target) return s;
    for (const p of target.permissions) {
      if (!p.expiresAt || p.expiresAt > now) s.add(p.permission);
    }
    return s;
  }, [target, now]);
  const missingPerms = ONE_TAP_PERMS.filter((p) => !grantedSet.has(p.id));
  const readyToMirror = Boolean(target && target.online && target.serial && target.trust === "trusted" && missingPerms.length === 0);

  const startNow = async () => {
    if (!target) return;
    setBusy(true);
    try {
      const { api } = await import("@/lib/api");
      if (target.online && target.serial && missingPerms.length > 0) {
        let latest = target;
        for (const perm of missingPerms) {
          latest = await api.setPermission(target.id, perm.id, true, null);
        }
        setDevices(devices.map((d) => (d.id === latest.id ? latest : d)));
      }
      await api.startMirror({
        deviceId: target.id,
        profileId: settings.defaultMirrorProfileId || "builtin-balanced",
      });
      setConfirmOpen(false);
      pushToast({ kind: "success", title: "Mirror started", message: target.alias || target.name });
    } catch (err) {
      const { errorText } = await import("@/lib/api");
      pushToast({ kind: "error", title: "Could not start mirror", message: errorText(err) });
    } finally {
      setBusy(false);
    }
  };

  const stopNow = async () => {
    if (!activeMirror) return;
    setBusy(true);
    try {
      const { api } = await import("@/lib/api");
      await api.stopMirror(activeMirror.id);
      pushToast({ kind: "info", title: "Mirror stopped" });
    } catch (err) {
      const { errorText } = await import("@/lib/api");
      pushToast({ kind: "error", title: "Could not stop mirror", message: errorText(err) });
    } finally {
      setBusy(false);
    }
  };

  if (!target) {
    return (
      <Card className="p-7 sm:p-8">
        <div className="mx-auto flex max-w-lg flex-col items-center text-center">
          <span className="grid size-14 place-items-center rounded-2xl border border-line bg-surface-2 text-primary-strong">
            <Smartphone className="size-7" />
          </span>
          <h2 className="mt-4 text-xl font-extrabold tracking-[-0.02em] text-fg">Plug in your phone to start</h2>
          <p className="mt-2 text-sm leading-relaxed text-fg-muted">
            Connect via USB with USB debugging enabled, or pair over trusted home Wi-Fi.
          </p>
          <div className="mt-5 flex flex-wrap justify-center gap-2.5">
            <Button variant="primary" onClick={() => void refreshDevices({ quiet: false })}>
              <RefreshCw />
              Scan for phone
            </Button>
            <Button variant="secondary" onClick={() => onNavigate("connectivity")}>
              Wi-Fi setup
            </Button>
          </div>
        </div>
      </Card>
    );
  }

  return (
    <Card className="p-6 sm:p-8">
      <div className="flex flex-col gap-6 md:flex-row md:items-center md:justify-between">
        <div className="flex min-w-0 items-center gap-4">
          <DeviceAvatar kind={target.kind} size="lg" />
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-2">
              <h2 className="truncate text-xl font-extrabold tracking-[-0.02em] text-fg">
                {target.alias || target.name}
              </h2>
              <Badge tone={target.online ? "success" : "warning"}>
                {activeMirror ? "Mirroring live" : target.online ? "Ready" : target.status}
              </Badge>
            </div>
            <p className="mt-1 text-xs text-fg-muted">
              {target.battery?.level != null ? `Battery ${target.battery.level}% · ` : ""}
              {target.transport === "adb_usb" ? "USB (Encrypted physical link)" : "Local Wi-Fi"}
              {missingPerms.length > 0 && target.online
                ? ` · ${missingPerms.length} permission${missingPerms.length === 1 ? "" : "s"} needed`
                : " · All permissions granted"}
            </p>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2.5">
          {activeMirror ? (
            <Button variant="danger" size="lg" loading={busy} onClick={() => void stopNow()}>
              Stop Mirror
            </Button>
          ) : !target.online ? (
            <Button variant="secondary" size="lg" onClick={() => onNavigate("connectivity")}>
              Finish Connection
            </Button>
          ) : readyToMirror ? (
            <Button variant="primary" size="lg" loading={busy} onClick={() => void startNow()}>
              <MonitorPlay />
              Mirror Now
            </Button>
          ) : (
            <Button variant="primary" size="lg" loading={busy} onClick={() => setConfirmOpen(true)}>
              <ShieldCheck />
              Authorize &amp; Mirror
            </Button>
          )}
          <Button variant="secondary" size="sm" onClick={() => onNavigate("files")}>
            <FolderOpen />
            Files
          </Button>
        </div>
      </div>

      <Dialog
        open={confirmOpen}
        onClose={() => setConfirmOpen(false)}
        title="One-tap permission approval"
        description={`Explicitly grant these permissions to ${target.alias || target.name} and start mirroring immediately.`}
        footer={
          <div className="flex items-center justify-end gap-2">
            <Button variant="secondary" size="sm" onClick={() => setConfirmOpen(false)}>
              Cancel
            </Button>
            <Button variant="primary" size="sm" loading={busy} onClick={() => void startNow()}>
              <ShieldCheck />
              Grant &amp; Start Mirror
            </Button>
          </div>
        }
      >
        <ul className="flex flex-col gap-2">
          {ONE_TAP_PERMS.map((perm) => {
            const already = grantedSet.has(perm.id);
            return (
              <li
                key={perm.id}
                className="flex items-center justify-between rounded-xl border border-line bg-surface-2/60 px-3.5 py-2.5 text-xs"
              >
                <div>
                  <div className="font-bold text-fg">{perm.label}</div>
                  <div className="text-fg-muted">{perm.note}</div>
                </div>
                <Badge tone={already ? "success" : "primary"}>
                  {already ? "Granted" : "Will grant"}
                </Badge>
              </li>
            );
          })}
        </ul>
      </Dialog>
    </Card>
  );
}

/* ------------------------------------------------------------ Quick actions */

function QuickActions({ onNavigate }: { onNavigate: (p: "mirror" | "files" | "connectivity") => void }) {
  const devices = useAppStore((s) => s.devices);
  const link = useAppStore((s) => s.link);
  const transfers = useAppStore((s) => s.transfers);
  const mirrors = useAppStore((s) => s.mirrors);
  const privacy = useAppStore((s) => s.privacy);

  const onlineAndroid = devices.filter((d) => d.online && d.kind.startsWith("android")).length;
  const activeTransfers = transfers.filter((t) => t.status === "active" || t.status === "queued").length;

  const actions = [
    {
      title: "Open Mirror Studio",
      subtitle: mirrors.length > 0 ? `${mirrors.length} session${mirrors.length === 1 ? "" : "s"} running` : `${onlineAndroid} Android device${onlineAndroid === 1 ? "" : "s"} online`,
      icon: MonitorPlay,
      tone: "from-primary/25 to-primary/5 text-primary-strong",
      run: () => onNavigate("mirror"),
    },
    {
      title: "Send a file",
      subtitle: activeTransfers > 0 ? `${activeTransfers} transfer${activeTransfers === 1 ? "" : "s"} in progress` : "Verified ADB transfers",
      icon: ArrowUpFromLine,
      tone: "from-accent/25 to-accent/5 text-accent",
      run: () => onNavigate("files"),
    },
    {
      title: link.running ? "Link listener is live" : "Pair over MIRRORA Link",
      subtitle: link.running ? `Listening on port ${link.port}` : "Off until you start it",
      icon: Radio,
      tone: "from-info/25 to-info/5 text-info",
      run: () => onNavigate("connectivity"),
    },
    {
      title: "Emergency Privacy Lock",
      subtitle: privacy.pinSet ? "PIN protected" : "One shortcut cuts remote access",
      icon: Siren,
      tone: "from-danger/25 to-danger/5 text-danger",
      run: () => void engagePrivacyLock(),
      disabled: privacy.locked,
    },
  ];

  return (
    <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
      {actions.map((a) => {
        const Icon = a.icon;
        return (
          <button
            key={a.title}
            type="button"
            disabled={a.disabled}
            onClick={a.run}
            className="panel focus-ring group flex items-center gap-3.5 px-4 py-3.5 text-left transition-[border-color,transform,box-shadow] duration-200 hover:-translate-y-0.5 hover:border-line-strong hover:shadow-soft disabled:opacity-50"
          >
            <span className={cn("grid size-11 shrink-0 place-items-center rounded-xl border border-line bg-gradient-to-br", a.tone)}>
              <Icon className="size-5" />
            </span>
            <span className="min-w-0 flex-1">
              <span className="block truncate text-[13.5px] font-bold text-fg">{a.title}</span>
              <span className="mt-0.5 block truncate text-xs text-fg-muted">{a.subtitle}</span>
            </span>
            <ArrowRight className="size-4 shrink-0 text-fg-subtle transition-transform group-hover:translate-x-0.5 group-hover:text-fg" />
          </button>
        );
      })}
    </div>
  );
}

/* --------------------------------------------------------------- Ecosystem */

function EcosystemWidget() {
  const identity = useAppStore((s) => s.identity);
  const link = useAppStore((s) => s.link);
  const settings = useAppStore((s) => s.settings);
  const tools = useAppStore((s) => s.tools);
  const adbError = useAppStore((s) => s.adbError);
  const devices = useAppStore((s) => s.devices);
  const setPage = useAppStore((s) => s.setPage);

  const adb = tools.find((t) => t.name.toLowerCase() === "adb");
  const scrcpy = tools.find((t) => t.name.toLowerCase() === "scrcpy");
  const adbOk = adb ? adb.available : !adbError;
  const scrcpyOk = scrcpy?.available ?? false;
  const online = devices.filter((d) => d.online).length;

  return (
    <Card className="relative h-full overflow-hidden p-5">
      <div aria-hidden="true" className="bg-grid pointer-events-none absolute inset-0 opacity-40 [mask-image:radial-gradient(ellipse_at_top_right,black,transparent_70%)]" />
      <div className="relative flex flex-col gap-4">
        <div className="flex items-start justify-between gap-3">
          <div className="min-w-0">
            <div className="flex items-center gap-2">
              <span className="grid size-8 place-items-center rounded-[10px] border border-success/25 bg-success-soft text-success">
                <ShieldCheck className="size-4" />
              </span>
              <div>
                <p className="text-[13.5px] font-bold text-fg">{settings.deviceName}</p>
                <p className="text-[11.5px] text-fg-muted">This desktop's MIRRORA identity</p>
              </div>
            </div>
          </div>
          <Badge tone={link.running ? "success" : "neutral"}>
            <StatusDot tone={link.running ? "success" : "neutral"} className="size-1.5" />
            {link.running ? "Link live" : "Link off"}
          </Badge>
        </div>

        <div className="rounded-xl border border-line bg-surface-2/50 px-3.5 py-3">
          <div className="flex items-center justify-between gap-2">
            <span className="text-[10.5px] font-bold uppercase tracking-[0.12em] text-fg-subtle">Identity fingerprint</span>
            <button
              type="button"
              onClick={() => setPage("security")}
              className="text-[11.5px] font-semibold text-primary-strong hover:underline"
            >
              Security Center
            </button>
          </div>
          <p className="mt-1 break-all font-mono text-[12px] leading-relaxed text-fg">
            {identity?.fingerprint ?? "Identity is stored in Windows Credential Manager and is unavailable"}
          </p>
          <p className="mt-1 text-[11.5px] text-fg-muted">
            {identity ? `${identity.algorithm} · ${identity.storage}` : "No identity loaded"}
          </p>
        </div>

        <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
          <StatusCell label="Devices online" value={`${online} / ${devices.length}`} ok={online > 0} neutral={online === 0} />
          <StatusCell
            label="ADB"
            value={adbError ? "Needs attention" : adbOk ? "Detected" : "Not found"}
            ok={adbOk && !adbError}
            detail={adbError ? adbError : adb?.version ?? undefined}
          />
          <StatusCell
            label="scrcpy"
            value={scrcpyOk ? scrcpy?.version ?? "Detected" : "Not found"}
            ok={scrcpyOk}
            detail={scrcpy?.path ?? undefined}
          />
          <StatusCell
            label="Clipboard sync"
            value={settings.clipboardSyncEnabled ? (settings.clipboardAutoApply ? "Auto-apply on" : "Manual apply") : "Off"}
            ok={settings.clipboardSyncEnabled}
            neutral={!settings.clipboardSyncEnabled}
          />
        </div>

        <HonestNote>
          Nothing leaves this computer unless you explicitly start the Link listener or connect a device. There is no
          cloud account, telemetry pipeline or bundled remote service.
        </HonestNote>
      </div>
    </Card>
  );
}

function StatusCell({
  label,
  value,
  ok,
  neutral,
  detail,
}: {
  label: string;
  value: string;
  ok?: boolean;
  neutral?: boolean;
  detail?: string;
}) {
  return (
    <div className="rounded-xl border border-line bg-surface-2/40 px-3 py-2.5" title={detail}>
      <p className="text-[10px] font-bold uppercase tracking-[0.12em] text-fg-subtle">{label}</p>
      <p className="mt-0.5 flex items-center gap-1.5 text-[13px] font-bold text-fg">
        <StatusDot tone={neutral ? "neutral" : ok ? "success" : "warning"} />
        <span className="truncate">{value}</span>
      </p>
    </div>
  );
}

/* ----------------------------------------------------------------- Devices */

function DevicesWidget({ onNavigate }: { onNavigate: (p: "devices" | "connectivity") => void }) {
  const devices = useAppStore((s) => s.devices);
  const openDevice = useAppStore((s) => s.openDevice);
  const now = useNow(20_000);
  const sorted = [...devices].sort((a, b) => Number(b.online) - Number(a.online) || (b.lastSeenAt ?? 0) - (a.lastSeenAt ?? 0));
  const shown = sorted.slice(0, 5);

  return (
    <Card className="flex h-full flex-col p-5">
      <CardHeader
        icon={Smartphone}
        title="Devices"
        description={`${devices.filter((d) => d.online).length} online · ${devices.length} known`}
        action={
          <Button variant="ghost" size="xs" onClick={() => onNavigate("devices")}>
            View all
            <ArrowRight />
          </Button>
        }
      />
      <div className="mt-3.5 flex flex-1 flex-col">
        {devices.length === 0 ? (
          <EmptyState
            compact
            icon={Smartphone}
            title="No devices discovered yet"
            description="Connect an Android device with USB debugging enabled, or pair a MIRRORA peer over Link."
            action={
              <Button variant="primary" size="sm" onClick={() => onNavigate("connectivity")}>
                Open Connectivity
              </Button>
            }
          />
        ) : (
          <ul className="flex flex-col gap-1.5">
            {shown.map((d) => (
              <li key={d.id}>
                <button
                  type="button"
                  onClick={() => openDevice(d.id)}
                  className="focus-ring group flex w-full items-center gap-3 rounded-xl border border-transparent px-2 py-2 text-left transition-colors hover:border-line hover:bg-surface-2/60"
                >
                  <DeviceAvatar kind={d.kind} online={d.online} size="sm" />
                  <span className="min-w-0 flex-1">
                    <span className="flex items-center gap-2">
                      <span className="truncate text-[13px] font-bold text-fg">{d.alias || d.name}</span>
                      {d.trust === "revoked" ? <Badge tone="danger">Revoked</Badge> : d.trust === "discovered" ? <Badge tone="warning">Discovered</Badge> : null}
                    </span>
                    <span className="mt-0.5 block truncate text-[11.5px] text-fg-muted">
                      {d.online ? `Online${d.battery?.level !== null && d.battery?.level !== undefined ? ` · ${d.battery.level}% battery${d.battery.charging ? " · charging" : ""}` : ""}` : d.status === "unauthorized" ? "Waiting for USB debugging authorization" : `Offline · seen ${timeAgo(d.lastSeenAt, now)}`}
                    </span>
                  </span>
                  <ArrowRight className="size-3.5 shrink-0 text-fg-subtle opacity-0 transition-opacity group-hover:opacity-100" />
                </button>
              </li>
            ))}
          </ul>
        )}
        {devices.length > shown.length ? (
          <p className="mt-2 px-2 text-[11.5px] text-fg-subtle">and {devices.length - shown.length} more…</p>
        ) : null}
      </div>
    </Card>
  );
}

/* ------------------------------------------------------------- Active work */

function ActiveWorkWidget({ onNavigate }: { onNavigate: (p: "mirror" | "multi" | "connectivity") => void }) {
  const mirrors = useAppStore((s) => s.mirrors);
  const link = useAppStore((s) => s.link);
  const spaces = useAppStore((s) => s.spaces);
  const pushToast = useAppStore((s) => s.pushToast);
  const [stopping, setStopping] = React.useState<string | null>(null);

  const stop = async (id: string) => {
    setStopping(id);
    try {
      const { api } = await import("@/lib/api");
      await api.stopMirror(id);
      pushToast({ kind: "info", title: "Mirror session stopped" });
    } catch (err) {
      pushToast({ kind: "error", title: "Could not stop the session", message: err instanceof Error ? err.message : String(err) });
    } finally {
      setStopping(null);
    }
  };

  const empty = mirrors.length === 0 && link.sessions.length === 0;

  return (
    <Card className="flex h-full flex-col p-5">
      <CardHeader
        icon={Activity}
        title="Active work"
        description="Live mirror sessions and MIRRORA Link connections"
        action={
          <div className="flex items-center gap-1">
            <Button variant="ghost" size="xs" onClick={() => onNavigate("multi")}>
              Spaces
            </Button>
            <Button variant="ghost" size="xs" onClick={() => onNavigate("connectivity")}>
              Link
              <ArrowRight />
            </Button>
          </div>
        }
      />
      <div className="mt-3.5 flex flex-1 flex-col gap-2">
        {empty ? (
          <EmptyState
            compact
            icon={MonitorPlay}
            title="Nothing is running"
            description={
              spaces.length > 0
                ? `${spaces.length} saved space${spaces.length === 1 ? "" : "s"} can be restored from Multi-Screen Studio.`
                : "Start a mirror session or a Link session and it will appear here while it runs."
            }
            action={
              <Button variant="secondary" size="sm" onClick={() => onNavigate("mirror")}>
                Open Mirror Studio
              </Button>
            }
          />
        ) : null}

        {mirrors.map((m) => (
          <div key={m.id} className="flex items-center gap-3 rounded-xl border border-line bg-surface-2/50 px-3.5 py-2.5">
            <span className="relative grid size-9 shrink-0 place-items-center rounded-xl border border-primary/25 bg-primary-soft text-primary-strong">
              <MonitorPlay className="size-4" />
              {!m.noWindow ? <StatusDot tone="success" pulse className="absolute -right-0.5 -top-0.5 border-2 border-surface" /> : null}
            </span>
            <div className="min-w-0 flex-1">
              <p className="truncate text-[13px] font-bold text-fg">{m.deviceName}</p>
              <p className="truncate text-[11.5px] text-fg-muted">
                {m.profileName} · PID {m.pid} · {m.noWindow ? "headless" : "window open"}
                {m.recording ? " · recording" : ""}
              </p>
            </div>
            <Button variant="danger-soft" size="xs" loading={stopping === m.id} onClick={() => void stop(m.id)}>
              Stop
            </Button>
          </div>
        ))}

        {link.sessions.map((s) => (
          <div key={s.id} className="flex items-center gap-3 rounded-xl border border-line bg-surface-2/50 px-3.5 py-2.5">
            <span className="grid size-9 shrink-0 place-items-center rounded-xl border border-info/25 bg-info-soft text-info">
              <Radio className="size-4" />
            </span>
            <div className="min-w-0 flex-1">
              <p className="truncate text-[13px] font-bold text-fg">{s.deviceName}</p>
              <p className="truncate text-[11.5px] text-fg-muted">
                Link {s.direction} · TLS 1.3 · since {formatDateTime(s.establishedAt)}
              </p>
            </div>
            <Badge tone="info">Clipboard only</Badge>
          </div>
        ))}

        {link.pendingApprovals.length > 0 ? (
          <button
            type="button"
            onClick={() => onNavigate("connectivity")}
            className="focus-ring flex items-center gap-2 rounded-xl border border-warning/30 bg-warning-soft px-3.5 py-2.5 text-left text-xs font-semibold text-warning"
          >
            <TriangleExclamationPoint className="size-4 shrink-0" />
            {link.pendingApprovals.length} connection approval{link.pendingApprovals.length === 1 ? "" : "s"} waiting in Connectivity
          </button>
        ) : null}
      </div>
    </Card>
  );
}

/* --------------------------------------------------------------- Transfers */

function TransfersWidget({ onNavigate }: { onNavigate: (p: "files") => void }) {
  const transfers = useAppStore((s) => s.transfers);
  const recent = transfers.slice(0, 4);
  const active = transfers.filter((t) => t.status === "active" || t.status === "queued" || t.status === "paused");

  return (
    <Card className="flex h-full flex-col p-5">
      <CardHeader
        icon={FolderOpen}
        title="Transfers"
        description={active.length > 0 ? `${active.length} in progress` : "No transfers in progress"}
        action={
          <Button variant="ghost" size="xs" onClick={() => onNavigate("files")}>
            File Hub
            <ArrowRight />
          </Button>
        }
      />
      <div className="mt-3.5 flex flex-1 flex-col gap-2">
        {recent.length === 0 ? (
          <EmptyState
            compact
            icon={FolderOpen}
            title="No transfers yet"
            description="Send or pull files over ADB with SHA-256 verification. The file list will fill in as you work."
          />
        ) : (
          recent.map((t) => {
            const p = percent(t.transferredBytes, t.totalBytes);
            const tone = t.status === "failed" ? "danger" : t.status === "completed" ? "success" : t.status === "paused" ? "warning" : "primary";
            return (
              <div key={t.id} className="rounded-xl border border-line bg-surface-2/40 px-3.5 py-2.5">
                <div className="flex items-center justify-between gap-2">
                  <p className="min-w-0 truncate text-xs font-bold text-fg">{basename(t.localPath)}</p>
                  <Badge tone={t.status === "completed" ? "success" : t.status === "failed" ? "danger" : t.status === "paused" ? "warning" : "primary"}>
                    {t.status === "active" ? (t.direction === "upload" ? "Uploading" : "Downloading") : t.status}
                  </Badge>
                </div>
                <div className="mt-1 flex items-center justify-between gap-2 text-[11px] text-fg-muted">
                  <span className="truncate">{t.deviceName}</span>
                  <span className="shrink-0 font-mono">
                    {formatBytes(t.transferredBytes, 0)} / {formatBytes(t.totalBytes, 0)}
                  </span>
                </div>
                {t.status === "active" || t.status === "paused" ? (
                  <Progress value={p} tone={tone === "warning" ? "warning" : "primary"} className="mt-2" />
                ) : null}
                {t.error ? <p className="mt-1 truncate text-[11px] text-danger">{t.error}</p> : null}
              </div>
            );
          })
        )}
      </div>
    </Card>
  );
}

/* -------------------------------------------------------------- Automation */

function AutomationWidget({ onNavigate }: { onNavigate: (p: "automation") => void }) {
  const workflows = useAppStore((s) => s.workflows);
  const runs = useAppStore((s) => s.workflowRuns);
  const settings = useAppStore((s) => s.settings);
  const now = useNow(15_000);
  const enabled = workflows.filter((w) => w.enabled);
  const eventDriven = enabled.filter((w) => w.trigger.type !== "manual");

  return (
    <Card className="flex h-full flex-col p-5">
      <CardHeader
        icon={Workflow}
        title="Automation"
        description={`${enabled.length} enabled · ${eventDriven.length} event-driven`}
        action={
          <Button variant="ghost" size="xs" onClick={() => onNavigate("automation")}>
            Studio
            <ArrowRight />
          </Button>
        }
      />
      <div className="mt-3.5 flex flex-1 flex-col gap-2">
        {!settings.automationEnabled ? (
          <div className="rounded-xl border border-warning/30 bg-warning-soft px-3.5 py-2.5 text-xs text-warning">
            The automation engine is switched off in Settings. Workflows will not fire on events.
          </div>
        ) : null}
        {workflows.length === 0 ? (
          <EmptyState
            compact
            icon={Workflow}
            title="No workflows yet"
            description="Start from a template such as “Notify when a trusted device connects” — all actions run locally."
            action={
              <Button variant="secondary" size="sm" onClick={() => onNavigate("automation")}>
                Browse templates
              </Button>
            }
          />
        ) : (
          <>
            <div className="grid grid-cols-3 gap-2">
              <MiniStat label="Enabled" value={String(enabled.length)} />
              <MiniStat label="Runs kept" value={String(runs.length)} />
              <MiniStat
                label="Last run"
                value={runs[0] ? timeAgo(runs[0].startedAt, now) : "—"}
                hint={runs[0]?.status}
              />
            </div>
            <ul className="flex flex-col gap-1.5">
              {workflows.slice(0, 3).map((w) => (
                <li key={w.id} className="flex items-center gap-2 rounded-xl border border-line bg-surface-2/40 px-3 py-2">
                  <StatusDot tone={w.enabled ? "success" : "neutral"} />
                  <span className="min-w-0 flex-1 truncate text-xs font-semibold text-fg">{w.name}</span>
                  <span className="shrink-0 text-[11px] text-fg-subtle">{w.actions.length} action{w.actions.length === 1 ? "" : "s"}</span>
                </li>
              ))}
            </ul>
          </>
        )}
      </div>
    </Card>
  );
}

function MiniStat({ label, value, hint }: { label: string; value: string; hint?: string }) {
  return (
    <div className="rounded-xl border border-line bg-surface-2/40 px-3 py-2.5">
      <p className="text-[10px] font-bold uppercase tracking-[0.12em] text-fg-subtle">{label}</p>
      <p className="mt-0.5 truncate text-[15px] font-extrabold text-fg">{value}</p>
      {hint ? <p className="truncate text-[10.5px] capitalize text-fg-subtle">{hint}</p> : null}
    </div>
  );
}

/* ----------------------------------------------------------------- Activity */

function severityTone(sev: string): string {
  return sev === "critical" ? "bg-danger" : sev === "warning" ? "bg-warning" : "bg-info";
}

function ActivityWidget({ onNavigate }: { onNavigate: (p: "security") => void }) {
  const audit = useAppStore((s) => s.audit);
  const now = useNow(20_000);
  const shown: AuditEntry[] = audit.slice(0, 6);

  return (
    <Card className="flex h-full flex-col p-5">
      <CardHeader
        icon={ClipboardList}
        title="Activity"
        description="Most recent local audit entries"
        action={
          <Button variant="ghost" size="xs" onClick={() => onNavigate("security")}>
            Audit log
            <ArrowRight />
          </Button>
        }
      />
      <div className="mt-3.5 flex flex-1 flex-col">
        {shown.length === 0 ? (
          <EmptyState compact icon={ClipboardList} title="No activity recorded yet" description="Actions you take are recorded locally in the audit log." />
        ) : (
          <ul className="flex flex-col">
            {shown.map((e, idx) => (
              <li key={e.id} className={cn("flex items-start gap-3 py-2.5", idx > 0 && "border-t border-line")}>
                <span className={cn("mt-1.5 size-2 shrink-0 rounded-full", severityTone(e.severity))} aria-hidden="true" />
                <div className="min-w-0 flex-1">
                  <div className="flex items-baseline justify-between gap-2">
                    <p className="truncate text-xs font-bold text-fg">{e.action}</p>
                    <span className="shrink-0 text-[11px] text-fg-subtle">{timeAgo(e.ts, now)}</span>
                  </div>
                  <p className="mt-0.5 line-clamp-2 text-[11.5px] leading-relaxed text-fg-muted">{e.detail}</p>
                </div>
              </li>
            ))}
          </ul>
        )}
      </div>
    </Card>
  );
}

/* -------------------------------------------------------- Customise dialog */

function CustomizeDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const settings = useAppStore((s) => s.settings);
  const updateSettings = useAppStore((s) => s.updateSettings);
  const layout = normalizeLayout(settings.dashboardLayout);
  const hidden = new Set(settings.dashboardHidden);

  return (
    <Dialog
      open={open}
      onClose={onClose}
      title="Customise dashboard"
      description="Show, hide and reorder Overview widgets. Changes are saved immediately."
      icon={<SlidersHorizontal className="size-4" />}
      size="md"
      footer={
        <Button variant="primary" size="sm" onClick={onClose}>
          Done
        </Button>
      }
    >
      <ul className="flex flex-col gap-2">
        {layout.map((id, idx) => {
          const meta = DASHBOARD_WIDGETS[id as DashboardWidgetId];
          if (!meta) return null;
          const visible = !hidden.has(id);
          return (
            <li key={id} className="flex items-center gap-3 rounded-xl border border-line bg-surface-2/40 px-3 py-2.5">
              <GripVertical className="size-4 shrink-0 text-fg-subtle" />
              <div className="min-w-0 flex-1">
                <p className="text-[13px] font-semibold text-fg">{widgetLabel(id)}</p>
                <p className="truncate text-[11.5px] text-fg-muted">{meta.description}</p>
              </div>
              <div className="flex shrink-0 items-center gap-1">
                <Button
                  variant="ghost"
                  size="icon-xs"
                  aria-label={`Move ${meta.label} up`}
                  disabled={idx === 0}
                  onClick={() => void updateSettings({ dashboardLayout: moveWidget(layout, id, -1) })}
                >
                  <ArrowUp />
                </Button>
                <Button
                  variant="ghost"
                  size="icon-xs"
                  aria-label={`Move ${meta.label} down`}
                  disabled={idx === layout.length - 1}
                  onClick={() => void updateSettings({ dashboardLayout: moveWidget(layout, id, 1) })}
                >
                  <ArrowDown />
                </Button>
                <Button
                  variant="ghost"
                  size="icon-xs"
                  aria-label={visible ? `Hide ${meta.label}` : `Show ${meta.label}`}
                  title={visible ? "Hide widget" : "Show widget"}
                  onClick={() => void updateSettings({ dashboardHidden: toggleHidden(settings.dashboardHidden, id) })}
                >
                  {visible ? <Eye /> : <EyeOff />}
                </Button>
              </div>
            </li>
          );
        })}
      </ul>
    </Dialog>
  );
}
