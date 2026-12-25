import * as React from "react";
import {
  BatteryCharging,
  CircleCheck,
  HardDrive,
  RefreshCw,
  Search,
  ShieldCheck,
  ShieldOff,
  Smartphone,
  TriangleExclamationPoint,
  Wifi,
} from "lucide-react";
import { useAppStore } from "@/store/app";
import { PageBody, PageHeader } from "@/components/layout/PageHeader";
import { Button } from "@/components/ui/button";
import {
  Alert,
  Badge,
  Card,
  DeviceAvatar,
  EmptyState,
  Input,
  Segmented,
  Stat,
  StatusDot,
} from "@/components/ui/primitives";
import { deviceKindLabel, transportLabel } from "@/lib/constants";
import { formatBytes, shortFingerprint, timeAgo } from "@/lib/format";
import { useNow } from "@/lib/hooks";
import { refreshDevices } from "@/lib/actions";
import type { Device } from "@/lib/types";

type Filter = "all" | "online" | "trusted" | "attention" | "revoked";

function needsAttention(d: Device): boolean {
  return d.status === "unauthorized" || d.trust === "revoked" || (d.trust === "trusted" && !d.online) || !!d.lastError;
}

export default function DevicesPage() {
  const devices = useAppStore((s) => s.devices);
  const openDevice = useAppStore((s) => s.openDevice);
  const setPage = useAppStore((s) => s.setPage);
  const adbError = useAppStore((s) => s.adbError);
  const now = useNow(20_000);
  const [query, setQuery] = React.useState("");
  const [filter, setFilter] = React.useState<Filter>("all");
  const [refreshing, setRefreshing] = React.useState(false);

  const stats = React.useMemo(
    () => ({
      total: devices.length,
      online: devices.filter((d) => d.online).length,
      trusted: devices.filter((d) => d.trust === "trusted").length,
      attention: devices.filter(needsAttention).length,
      revoked: devices.filter((d) => d.trust === "revoked").length,
      unauthorized: devices.filter((d) => d.status === "unauthorized").length,
    }),
    [devices],
  );

  const filtered = React.useMemo(() => {
    const q = query.trim().toLowerCase();
    return devices
      .filter((d) => {
        if (filter === "online") return d.online;
        if (filter === "trusted") return d.trust === "trusted";
        if (filter === "revoked") return d.trust === "revoked";
        if (filter === "attention") return needsAttention(d);
        return true;
      })
      .filter((d) => {
        if (!q) return true;
        const hay = [d.name, d.alias, d.model, d.manufacturer, d.serial, d.address, d.id, d.androidVersion]
          .filter(Boolean)
          .join(" ")
          .toLowerCase();
        return q.split(/\s+/).every((t) => hay.includes(t));
      })
      .sort(
        (a, b) =>
          Number(b.online) - Number(a.online) ||
          Number(b.trust === "trusted") - Number(a.trust === "trusted") ||
          (b.lastSeenAt ?? 0) - (a.lastSeenAt ?? 0),
      );
  }, [devices, filter, query]);

  const doRefresh = async () => {
    setRefreshing(true);
    await refreshDevices({ quiet: true });
    setRefreshing(false);
  };

  return (
    <PageBody>
      <PageHeader
        icon={Smartphone}
        title="Devices"
        description="Every device MIRRORA knows about, with its real identity, trust state and independent permission grants. Nothing is trusted or granted silently."
        actions={
          <Button variant="secondary" size="sm" loading={refreshing} onClick={() => void doRefresh()}>
            <RefreshCw />
            Refresh
          </Button>
        }
      />

      <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
        <Stat icon={Smartphone} label="Known devices" value={stats.total} hint={`${stats.unauthorized} awaiting USB authorization`} />
        <Stat icon={Wifi} label="Online now" value={stats.online} hint="Reported by ADB and Link" tone={stats.online > 0 ? "success" : "default"} />
        <Stat icon={ShieldCheck} label="Trusted" value={stats.trusted} hint="Authorized or paired" tone="primary" />
        <Stat
          icon={stats.attention > 0 ? TriangleExclamationPoint : CircleCheck}
          label="Needs attention"
          value={stats.attention}
          hint={stats.revoked > 0 ? `${stats.revoked} revoked` : "No revoked devices"}
          tone={stats.attention > 0 ? "warning" : "default"}
        />
      </div>

      {adbError ? (
        <Alert tone="warning" icon={TriangleExclamationPoint} title="ADB reported a problem">
          {adbError}
        </Alert>
      ) : null}

      {stats.unauthorized > 0 ? (
        <Alert tone="warning" icon={TriangleExclamationPoint} title="A device is waiting for USB debugging authorization">
          Unlock the device and accept the “Allow USB debugging” prompt for this computer. MIRRORA never auto-authorizes a
          device or silently grants permissions.
        </Alert>
      ) : null}

      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="relative w-full max-w-xs">
          <Search className="pointer-events-none absolute left-3 top-1/2 size-4 -translate-y-1/2 text-fg-subtle" />
          <Input
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Search name, model, serial…"
            aria-label="Search devices"
            className="pl-9"
          />
        </div>
        <Segmented<Filter>
          value={filter}
          onChange={setFilter}
          size="sm"
          options={[
            { value: "all", label: `All ${stats.total}` },
            { value: "online", label: "Online" },
            { value: "trusted", label: "Trusted" },
            { value: "attention", label: "Attention" },
            { value: "revoked", label: "Revoked" },
          ]}
        />
      </div>

      {devices.length === 0 ? (
        <EmptyState
          icon={Smartphone}
          title="No devices yet"
          description="Connect an Android device over USB with USB debugging enabled, connect over ADB Wi-Fi, or pair a MIRRORA peer on your local network."
          action={
            <Button variant="primary" size="sm" onClick={() => setPage("connectivity")}>
              <Wifi />
              Open Connectivity
            </Button>
          }
        />
      ) : filtered.length === 0 ? (
        <EmptyState
          icon={Search}
          title="No device matches these filters"
          description="Clear the search or pick another filter to see your devices again."
          action={
            <Button
              variant="secondary"
              size="sm"
              onClick={() => {
                setQuery("");
                setFilter("all");
              }}
            >
              Reset filters
            </Button>
          }
        />
      ) : (
        <div className="grid gap-3 lg:grid-cols-2">
          {filtered.map((d) => (
            <DeviceCard key={d.id} device={d} now={now} onOpen={() => openDevice(d.id)} />
          ))}
        </div>
      )}

      {devices.length > 0 ? (
        <p className="text-[11.5px] leading-relaxed text-fg-subtle">
          MIRRORA Link peers that leave the network stay listed as offline until removed. Device records are stored only in
          the local MIRRORA database on this PC.
        </p>
      ) : null}
    </PageBody>
  );
}

function DeviceCard({ device: d, now, onOpen }: { device: Device; now: number; onOpen: () => void }) {
  const grants = d.permissions.filter((p) => p.expiresAt === null || p.expiresAt > now);
  const statusLabel = d.online ? "Online" : d.status === "unauthorized" ? "Unauthorized" : d.status === "connecting" ? "Connecting" : "Offline";

  return (
    <Card interactive className="flex flex-col gap-3 p-4">
      <div className="flex items-start gap-3">
        <DeviceAvatar kind={d.kind} online={d.online} />
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <h3 className="truncate text-[14px] font-extrabold tracking-[-0.01em] text-fg">{d.alias || d.name}</h3>
            {d.trust === "trusted" ? (
              <Badge tone="success">
                <ShieldCheck />
                Trusted
              </Badge>
            ) : d.trust === "revoked" ? (
              <Badge tone="danger">
                <ShieldOff />
                Revoked
              </Badge>
            ) : (
              <Badge tone="warning">Discovered</Badge>
            )}
          </div>
          <p className="mt-1 flex flex-wrap items-center gap-x-2 gap-y-1 text-[11.5px] text-fg-muted">
            <span className="inline-flex items-center gap-1.5">
              <StatusDot
                tone={d.online ? "success" : d.status === "unauthorized" ? "warning" : d.trust === "revoked" ? "danger" : "neutral"}
                pulse={d.status === "connecting"}
              />
              {statusLabel}
            </span>
            <span className="text-fg-subtle">·</span>
            <span>{deviceKindLabel(d.kind)}</span>
            <span className="text-fg-subtle">·</span>
            <span>{transportLabel(d.transport)}</span>
          </p>
          <p className="mt-1 truncate font-mono text-[11px] text-fg-subtle">
            {d.serial ?? d.address ?? shortFingerprint(d.fingerprint) ?? d.id}
          </p>
        </div>
        <Button variant="secondary" size="sm" className="shrink-0" onClick={onOpen}>
          Manage
        </Button>
      </div>

      <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
        <MiniCell
          icon={BatteryCharging}
          label="Battery"
          value={d.battery?.level !== null && d.battery?.level !== undefined ? `${d.battery.level}%` : "—"}
          tone={
            d.battery?.level === null || d.battery?.level === undefined
              ? undefined
              : d.battery.level <= 15
                ? "text-danger"
                : d.battery.level <= 35
                  ? "text-warning"
                  : "text-success"
          }
        />
        <MiniCell icon={Smartphone} label="Screen" value={d.screen ? `${d.screen.width}×${d.screen.height}` : "—"} />
        <MiniCell
          icon={HardDrive}
          label="Storage free"
          value={d.storage ? formatBytes(d.storage.availableBytes, 0) : "—"}
        />
        <MiniCell icon={ShieldCheck} label="Permissions" value={`${grants.length} active`} tone={grants.length > 0 ? "text-primary-strong" : undefined} />
      </div>

      <div className="flex flex-wrap items-center justify-between gap-2 border-t border-line pt-2.5 text-[11.5px] text-fg-subtle">
        <span className="truncate">{d.trustBasis}</span>
        <span className="shrink-0">
          {d.online && d.adbRoundTripMs !== null ? `ADB ${d.adbRoundTripMs} ms · ` : ""}
          {d.lastSeenAt ? `seen ${timeAgo(d.lastSeenAt, now)}` : "not seen yet"}
        </span>
      </div>
    </Card>
  );
}

function MiniCell({
  icon: Icon,
  label,
  value,
  tone,
}: {
  icon: typeof Wifi;
  label: string;
  value: string;
  tone?: string;
}) {
  return (
    <div className="rounded-lg border border-line bg-surface-2/40 px-2.5 py-2">
      <p className="flex items-center gap-1 text-[10px] font-bold uppercase tracking-[0.1em] text-fg-subtle">
        <Icon className="size-3" />
        {label}
      </p>
      <p className={`mt-0.5 truncate text-[13px] font-bold ${tone ?? "text-fg"}`}>{value}</p>
    </div>
  );
}
