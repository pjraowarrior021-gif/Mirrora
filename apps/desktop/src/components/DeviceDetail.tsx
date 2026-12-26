import * as React from "react";
import {
  Activity,
  Ban,
  BatteryCharging,
  Check,
  Eye,
  HardDrive,
  Info,
  KeyRound,
  MonitorSmartphone,
  Pencil,
  RotateCcw,
  ShieldCheck,
  ShieldOff,
  Smartphone,
  Trash,
  TriangleExclamationPoint,
  Wifi,
  X,
} from "lucide-react";
import { api, errorText } from "@/lib/api";
import { useAppStore } from "@/store/app";
import { PERMISSIONS, PERMISSION_DURATIONS, deviceKindLabel, permissionMeta, transportLabel, type PermissionMeta } from "@/lib/constants";
import {
  formatBytes,
  formatDateTime,
  formatFingerprint,
  shortFingerprint,
  timeAgo,
} from "@/lib/format";
import type { Device } from "@/lib/types";
import { Button } from "@/components/ui/button";
import {
  Alert,
  Badge,
  CopyButton,
  DeviceAvatar,
  HonestNote,
  Separator,
  StatusDot,
  SupportBadge,
  Switch,
} from "@/components/ui/primitives";
import { ConfirmDialog, Dialog } from "@/components/ui/dialog";
import { cn } from "@/lib/cn";

function trustBadge(trust: Device["trust"]) {
  if (trust === "trusted") return <Badge tone="success"><ShieldCheck />Trusted</Badge>;
  if (trust === "revoked") return <Badge tone="danger"><ShieldOff />Revoked</Badge>;
  return <Badge tone="warning"><Info />Discovered</Badge>;
}

export function DeviceDetail() {
  const deviceId = useAppStore((s) => s.detailDeviceId);
  const devices = useAppStore((s) => s.devices);
  const openDevice = useAppStore((s) => s.openDevice);
  const setDevices = useAppStore((s) => s.setDevices);
  const pushToast = useAppStore((s) => s.pushToast);
  const setPage = useAppStore((s) => s.setPage);
  const openDeviceRef = openDevice;

  const device = React.useMemo(() => devices.find((d) => d.id === deviceId) ?? null, [devices, deviceId]);

  const [alias, setAlias] = React.useState("");
  const [editingName, setEditingName] = React.useState(false);
  const [grantDuration, setGrantDuration] = React.useState<number | null>(null);
  const [pendingGrant, setPendingGrant] = React.useState<PermissionMeta | null>(null);
  const [confirmRevoke, setConfirmRevoke] = React.useState(false);
  const [confirmRemove, setConfirmRemove] = React.useState(false);
  const [busy, setBusy] = React.useState<string | null>(null);

  React.useEffect(() => {
    if (device) {
      setAlias(device.alias ?? "");
      setEditingName(false);
    }
  }, [device?.id]); // eslint-disable-line react-hooks/exhaustive-deps

  React.useEffect(() => {
    if (deviceId && !device) openDeviceRef(null);
  }, [deviceId, device, openDeviceRef]);

  if (!device) return null;

  const close = () => {
    if (busy) return;
    openDevice(null);
  };

  const reconcile = async (fallback?: Device) => {
    try {
      const list = await api.listDevices();
      setDevices(list);
    } catch {
      if (fallback) setDevices(devices.map((d) => (d.id === fallback.id ? fallback : d)));
    }
  };

  const now = Date.now();
  const activeGrant = (perm: string) =>
    device.permissions.find((p) => p.permission === perm && (p.expiresAt === null || p.expiresAt > now));

  const grantCount = device.permissions.filter((p) => p.expiresAt === null || p.expiresAt > now).length;

  const applyGrant = async (meta: PermissionMeta, minutes: number | null) => {
    setBusy(`grant:${meta.id}`);
    try {
      const updated = await api.setPermission(device.id, meta.id, true, minutes);
      setDevices(devices.map((d) => (d.id === updated.id ? updated : d)));
      pushToast({
        kind: "success",
        title: `${meta.label} granted`,
        message: `${device.alias || device.name} · ${minutes === null ? "until revoked" : `for ${PERMISSION_DURATIONS.find((x) => x.minutes === minutes)?.label ?? `${minutes} min`}`}`,
      });
      await reconcile(updated);
    } catch (err) {
      pushToast({ kind: "error", title: `Could not grant ${meta.label.toLowerCase()}`, message: errorText(err) });
    } finally {
      setBusy(null);
    }
  };

  const onTogglePermission = (meta: PermissionMeta, next: boolean) => {
    if (busy) return;
    if (next) {
      if (meta.sensitive) setPendingGrant(meta);
      else void applyGrant(meta, grantDuration);
    } else {
      void revokePermission(meta);
    }
  };

  const revokePermission = async (meta: PermissionMeta) => {
    setBusy(`grant:${meta.id}`);
    try {
      const updated = await api.setPermission(device.id, meta.id, false, null);
      setDevices(devices.map((d) => (d.id === updated.id ? updated : d)));
      pushToast({ kind: "info", title: `${meta.label} revoked` });
      await reconcile(updated);
    } catch (err) {
      pushToast({ kind: "error", title: `Could not revoke ${meta.label.toLowerCase()}`, message: errorText(err) });
    } finally {
      setBusy(null);
    }
  };

  const saveAlias = async () => {
    const next = alias.trim();
    setBusy("alias");
    try {
      const updated = await api.renameDevice(device.id, next ? next : null);
      setDevices(devices.map((d) => (d.id === updated.id ? updated : d)));
      setEditingName(false);
      pushToast({ kind: "success", title: "Device renamed", message: next || "Alias cleared." });
      await reconcile(updated);
    } catch (err) {
      pushToast({ kind: "error", title: "Could not rename device", message: errorText(err) });
    } finally {
      setBusy(null);
    }
  };

  const doRevoke = async () => {
    setBusy("revoke");
    try {
      await api.revokeDevice(device.id);
      await reconcile();
      setConfirmRevoke(false);
      pushToast({ kind: "warning", title: "Trust revoked", message: "Permissions and active sessions for this device were cleared." });
    } catch (err) {
      pushToast({ kind: "error", title: "Could not revoke trust", message: errorText(err) });
    } finally {
      setBusy(null);
    }
  };

  const doRestore = async () => {
    setBusy("restore");
    try {
      const list = await api.restoreDevice(device.id);
      setDevices(list);
      pushToast({ kind: "info", title: "Trust restoration requested", message: "No permissions were re-granted." });
    } catch (err) {
      pushToast({ kind: "error", title: "Could not restore trust", message: errorText(err) });
    } finally {
      setBusy(null);
    }
  };

  const doRemove = async () => {
    setBusy("remove");
    try {
      await api.removeDevice(device.id);
      setConfirmRemove(false);
      openDevice(null);
      await reconcile();
      pushToast({ kind: "info", title: "Device removed", message: "It will reappear as discovered if it is connected again." });
    } catch (err) {
      pushToast({ kind: "error", title: "Could not remove device", message: errorText(err) });
    } finally {
      setBusy(null);
    }
  };

  const isAndroid = device.kind.startsWith("android");
  const isLink = device.transport === "mirrora_link" || device.id.startsWith("link:");
  const canMirror =
    device.trust === "trusted" && device.online && device.status === "online" && isAndroid && !!activeGrant("screen_view");
  const needsScreenPermission = device.trust === "trusted" && device.online && isAndroid && !activeGrant("screen_view");

  const startMirror = async () => {
    setBusy("mirror");
    try {
      const info = await api.startMirror({ deviceId: device.id, origin: "device-detail" });
      pushToast({ kind: "success", title: "Mirror session started", message: `${info.deviceName} · ${info.profileName}` });
    } catch (err) {
      pushToast({ kind: "error", title: "Could not start mirroring", message: errorText(err) });
    } finally {
      setBusy(null);
    }
  };

  const batteryTone = (level: number | null) =>
    level === null ? "text-fg-muted" : level <= 15 ? "text-danger" : level <= 35 ? "text-warning" : "text-success";

  const nestedOpen = !!pendingGrant || confirmRevoke || confirmRemove;

  return (
    <>
      <Dialog
        open={!!device}
        onClose={close}
        dismissible={!nestedOpen && !busy}
        size="lg"
        icon={<DeviceAvatar kind={device.kind} online={device.online} size="sm" />}
        title={
          <span className="flex flex-wrap items-center gap-2">
            {device.alias || device.name}
            {trustBadge(device.trust)}
            {device.kind === "android_tv" ? <Badge tone="primary">Android TV</Badge> : null}
          </span>
        }
        description={`${deviceKindLabel(device.kind)} · ${transportLabel(device.transport)} · ${device.online ? "Online" : device.status === "unauthorized" ? "Unauthorized" : "Offline"}`}
        footer={
          <>
            {device.trust === "trusted" ? (
              <Button
                variant="primary"
                size="sm"
                loading={busy === "mirror"}
                disabled={!canMirror || !!busy}
                title={
                  canMirror
                    ? "Start a supervised scrcpy session"
                    : isLink
                      ? "Screen streaming over MIRRORA Link is not implemented in this build"
                      : !isAndroid
                        ? "Mirroring is available for Android devices over ADB"
                        : !device.online
                          ? "The device is offline"
                          : needsScreenPermission
                            ? "Grant Screen viewing first"
                            : "Not available"
                }
                onClick={() => void startMirror()}
              >
                <MonitorSmartphone />
                Start mirroring
              </Button>
            ) : null}
            <Button
              variant="secondary"
              size="sm"
              onClick={() => {
                openDevice(null);
                setPage(isAndroid || isLink ? "files" : "connectivity");
              }}
            >
              {isAndroid || isLink ? "Open File Hub" : "Open Connectivity"}
            </Button>
            <Button variant="ghost" size="sm" onClick={close} disabled={!!busy}>
              Close
            </Button>
          </>
        }
      >
        <div className="flex flex-col gap-4">
          {device.trust === "revoked" ? (
            <Alert tone="danger" icon={ShieldOff} title="Trust was revoked">
              {isLink
                ? "This MIRRORA Link peer must be paired again from Connectivity. Revocation is final for this identity."
                : "All permissions and active sessions were cleared. Restoring trust does not re-grant any permission; you must grant each one again."}
            </Alert>
          ) : isLink ? (
            <Alert tone="primary" icon={KeyRound} title="Paired through MIRRORA Link">
              Identity is pinned to fingerprint <span className="font-mono">{shortFingerprint(device.fingerprint)}</span> after
              mutual pairing. Clipboard text is the only data plane available over Link in this build.
            </Alert>
          ) : null}

          {device.lastError &&
          device.lastError !== "Not currently visible to ADB." &&
          device.trust !== "revoked" ? (
            <Alert tone="warning" icon={TriangleExclamationPoint} title="Device reported a problem">
              {device.lastError}
            </Alert>
          ) : !device.online && device.trust !== "revoked" && device.status !== "unauthorized" ? (
            <Alert tone="info" title="Device is offline">
              Plug it in via USB with USB debugging enabled, or connect over trusted local Wi-Fi in Connectivity.
            </Alert>
          ) : null}

          {/* Identity */}
          <section>
            <h3 className="mb-2 text-[11px] font-bold uppercase tracking-[0.14em] text-fg-subtle">Identity</h3>
            <div className="grid gap-px overflow-hidden rounded-xl border border-line bg-line sm:grid-cols-2">
              <InfoRow
                label="Display name"
                action={
                  editingName ? (
                    <span className="flex items-center gap-1">
                      <Button size="icon-xs" variant="primary" aria-label="Save alias" disabled={busy === "alias"} onClick={() => void saveAlias()}>
                        <Check />
                      </Button>
                      <Button
                        size="icon-xs"
                        variant="ghost"
                        aria-label="Cancel renaming"
                        onClick={() => {
                          setEditingName(false);
                          setAlias(device.alias ?? "");
                        }}
                      >
                        <X />
                      </Button>
                    </span>
                  ) : (
                    <Button size="icon-xs" variant="ghost" aria-label="Edit alias" onClick={() => setEditingName(true)}>
                      <Pencil />
                    </Button>
                  )
                }
              >
                {editingName ? (
                  <input
                    autoFocus
                    value={alias}
                    maxLength={48}
                    onChange={(e) => setAlias(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") void saveAlias();
                      if (e.key === "Escape") {
                        e.stopPropagation();
                        setEditingName(false);
                        setAlias(device.alias ?? "");
                      }
                    }}
                    placeholder={device.name}
                    aria-label="Device alias"
                    className="h-7 w-full rounded-lg border border-primary/50 bg-bg-elev px-2 text-[13px] text-fg outline-none"
                  />
                ) : (
                  <span className="truncate">{device.alias || device.name}</span>
                )}
              </InfoRow>
              <InfoRow label="Trust basis">{device.trustBasis}</InfoRow>
              <InfoRow label="Device ID" mono action={<CopyButton text={device.id} label="Copy device ID" />}>
                <span className="block truncate">{device.id}</span>
              </InfoRow>
              <InfoRow label="Serial / address" mono>
                {device.serial ?? device.address ?? "—"}
              </InfoRow>
              <InfoRow label="Model">{device.model ?? "—"}</InfoRow>
              <InfoRow label="Manufacturer">{device.manufacturer ?? "—"}</InfoRow>
              <InfoRow label="Android">
                {device.androidVersion ? `${device.androidVersion}${device.sdk ? ` · API ${device.sdk}` : ""}` : "—"}
              </InfoRow>
              <InfoRow label="ABI" mono>
                {device.abi ?? "—"}
              </InfoRow>
              {device.fingerprint ? (
                <InfoRow
                  label="Cryptographic fingerprint"
                  mono
                  className="sm:col-span-2"
                  action={<CopyButton text={device.fingerprint} label="Copy fingerprint" />}
                >
                  <span className="block break-all text-[11.5px] leading-relaxed">{formatFingerprint(device.fingerprint)}</span>
                </InfoRow>
              ) : null}
              <InfoRow label="First seen">{formatDateTime(device.firstSeenAt)}</InfoRow>
              <InfoRow label="Last seen">
                {device.lastSeenAt ? `${formatDateTime(device.lastSeenAt)} (${timeAgo(device.lastSeenAt, now)})` : "—"}
              </InfoRow>
            </div>
          </section>

          {/* Live telemetry */}
          <section>
            <h3 className="mb-2 text-[11px] font-bold uppercase tracking-[0.14em] text-fg-subtle">
              Reported telemetry <span className="font-medium normal-case tracking-normal text-fg-subtle">(read from the device, never estimated)</span>
            </h3>
            <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-4">
              <TelemetryTile
                icon={BatteryCharging}
                label="Battery"
                value={device.battery?.level !== null && device.battery?.level !== undefined ? `${device.battery.level}%` : "—"}
                valueClass={batteryTone(device.battery?.level ?? null)}
                sub={
                  device.battery
                    ? `${device.battery.charging ? "Charging" : device.battery.status || "Discharging"}${device.battery.temperatureC !== null ? ` · ${device.battery.temperatureC}°C` : ""}`
                    : "Not reported"
                }
              />
              <TelemetryTile
                icon={Smartphone}
                label="Screen"
                value={device.screen ? `${device.screen.width}×${device.screen.height}` : "—"}
                sub={device.screen ? `${device.screen.densityDpi} dpi` : "Not reported"}
              />
              <TelemetryTile
                icon={HardDrive}
                label="Storage"
                value={device.storage ? formatBytes(device.storage.availableBytes, 0) : "—"}
                sub={device.storage ? `free of ${formatBytes(device.storage.totalBytes, 0)}` : "Not reported"}
              />
              <TelemetryTile
                icon={Activity}
                label="ADB round trip"
                value={device.adbRoundTripMs !== null ? `${device.adbRoundTripMs} ms` : "—"}
                sub={device.transport === "adb_wifi" ? "Over Wi-Fi" : "Over USB"}
              />
            </div>
          </section>

          {/* Permissions */}
          <section>
            <div className="mb-2 flex flex-wrap items-end justify-between gap-2">
              <div>
                <h3 className="text-[11px] font-bold uppercase tracking-[0.14em] text-fg-subtle">
                  Permissions <span className="ml-1 text-fg-muted normal-case tracking-normal">· {grantCount} active</span>
                </h3>
                <p className="mt-1 text-xs text-fg-muted">
                  Nothing is granted automatically. Each capability is independent and can be time-limited.
                </p>
              </div>
              <label className="flex items-center gap-2 text-[11.5px] font-semibold text-fg-muted">
                Grant duration
                <select
                  value={grantDuration === null ? "none" : String(grantDuration)}
                  onChange={(e) => setGrantDuration(e.target.value === "none" ? null : Number(e.target.value))}
                  className="h-8 rounded-lg border border-line bg-bg-elev px-2 text-xs font-medium text-fg outline-none focus:border-primary/60"
                  aria-label="Grant duration for new permissions"
                >
                  {PERMISSION_DURATIONS.map((d) => (
                    <option key={d.label} value={d.minutes === null ? "none" : String(d.minutes)}>
                      {d.label}
                    </option>
                  ))}
                </select>
              </label>
            </div>
            <div className="overflow-hidden rounded-xl border border-line">
              {PERMISSIONS.map((meta, idx) => {
                const grant = activeGrant(meta.id);
                const disabled = device.trust === "revoked" || !!busy;
                return (
                  <div
                    key={meta.id}
                    className={cn(
                      "flex items-start justify-between gap-3 bg-surface px-3.5 py-3",
                      idx > 0 && "border-t border-line",
                    )}
                  >
                    <div className="min-w-0">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="text-[13px] font-semibold text-fg">{permissionMeta(meta.id).label}</span>
                        {grant ? (
                          <Badge tone="success">
                            <Check />
                            {grant.expiresAt ? `Expires ${formatDateTime(grant.expiresAt)}` : "Active · until revoked"}
                          </Badge>
                        ) : (
                          <Badge tone="muted">Not granted</Badge>
                        )}
                      </div>
                      <p className="mt-1 text-xs leading-relaxed text-fg-muted">{meta.description}</p>
                      {grant && (meta.id === "clipboard" || meta.id === "persistent_session") && device.clipboardSync ? (
                        <p className="mt-1 text-[11px] text-fg-subtle">
                          {meta.id === "clipboard" ? "Device-level clipboard sync flag is on." : "Auto-reconnect flag is on."}
                        </p>
                      ) : null}
                    </div>
                    <Switch
                      checked={!!grant}
                      disabled={disabled}
                      label={`${meta.label} permission`}
                      onCheckedChange={(next) => onTogglePermission(meta, next)}
                      className="mt-0.5"
                    />
                  </div>
                );
              })}
            </div>
            <HonestNote className="mt-2">
              Audio, camera and notifications permissions only take effect where a transport supports them. Link data planes
              for audio, camera, notifications and remote input are not implemented in this build.
            </HonestNote>
          </section>

          {/* Capabilities */}
          <section>
            <h3 className="mb-2 text-[11px] font-bold uppercase tracking-[0.14em] text-fg-subtle">Capability report</h3>
            {device.capabilities.length === 0 ? (
              <p className="rounded-xl border border-dashed border-line px-3.5 py-3 text-xs text-fg-muted">
                No capability report has been produced for this device yet.
              </p>
            ) : (
              <div className="grid gap-2 sm:grid-cols-2">
                {device.capabilities.map((cap) => (
                  <div key={cap.id} className="rounded-xl border border-line bg-surface-2/40 px-3.5 py-2.5">
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-xs font-bold text-fg">{cap.label}</span>
                      <SupportBadge status={cap.status} />
                    </div>
                    <p className="mt-1 text-[11.5px] leading-relaxed text-fg-muted">{cap.detail}</p>
                  </div>
                ))}
              </div>
            )}
          </section>

          {/* Danger zone */}
          <section>
            <h3 className="mb-2 text-[11px] font-bold uppercase tracking-[0.14em] text-fg-subtle">Trust & removal</h3>
            <div className="flex flex-col gap-2 rounded-xl border border-line bg-surface-2/40 p-3.5">
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div className="min-w-0">
                  <p className="text-[13px] font-semibold text-fg">Revoke trust</p>
                  <p className="mt-0.5 text-xs leading-relaxed text-fg-muted">
                    Stops this device's mirror sessions, closes its Link session and clears every permission.
                  </p>
                </div>
                <div className="flex items-center gap-2">
                  {device.trust === "revoked" && !isLink ? (
                    <Button variant="secondary" size="sm" loading={busy === "restore"} disabled={!!busy} onClick={() => void doRestore()}>
                      <RotateCcw />
                      Restore trust
                    </Button>
                  ) : null}
                  <Button
                    variant="danger-soft"
                    size="sm"
                    disabled={device.trust === "revoked" || !!busy}
                    onClick={() => setConfirmRevoke(true)}
                  >
                    <Ban />
                    Revoke
                  </Button>
                </div>
              </div>
              <Separator />
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div className="min-w-0">
                  <p className="text-[13px] font-semibold text-fg">Remove device</p>
                  <p className="mt-0.5 text-xs leading-relaxed text-fg-muted">
                    Deletes the stored record, permissions and trust. An attached device reappears as discovered.
                  </p>
                </div>
                <Button variant="danger-soft" size="sm" disabled={!!busy} onClick={() => setConfirmRemove(true)}>
                  <Trash />
                  Remove
                </Button>
              </div>
            </div>
          </section>
        </div>
      </Dialog>

      <ConfirmDialog
        open={!!pendingGrant}
        onClose={() => setPendingGrant(null)}
        onConfirm={async () => {
          if (pendingGrant) await applyGrant(pendingGrant, grantDuration);
          setPendingGrant(null);
        }}
        icon={<Eye className="size-4" />}
        title={pendingGrant ? `Grant ${pendingGrant.label.toLowerCase()}?` : "Grant permission"}
        description={pendingGrant ? `To ${device.alias || device.name}${device.model ? ` (${device.model})` : ""}` : undefined}
        confirmLabel={grantDuration === null ? "Grant until revoked" : `Grant for ${PERMISSION_DURATIONS.find((d) => d.minutes === grantDuration)?.label}`}
        tone="primary"
      >
        <div className="flex flex-col gap-3">
          <p className="text-[13px] leading-relaxed text-fg-muted">{pendingGrant?.description}</p>
          <div className="rounded-xl border border-line bg-surface-2/50 px-3.5 py-3 text-xs leading-relaxed text-fg-muted">
            You can revoke this at any time from this panel or from Emergency Privacy Lock, which clears all grants.
          </div>
          <label className="flex items-center justify-between gap-3 text-xs font-semibold text-fg-muted">
            Duration
            <select
              value={grantDuration === null ? "none" : String(grantDuration)}
              onChange={(e) => setGrantDuration(e.target.value === "none" ? null : Number(e.target.value))}
              className="h-8 rounded-lg border border-line bg-bg-elev px-2 text-xs font-medium text-fg outline-none focus:border-primary/60"
            >
              {PERMISSION_DURATIONS.map((d) => (
                <option key={d.label} value={d.minutes === null ? "none" : String(d.minutes)}>
                  {d.label}
                </option>
              ))}
            </select>
          </label>
        </div>
      </ConfirmDialog>

      <ConfirmDialog
        open={confirmRevoke}
        onClose={() => setConfirmRevoke(false)}
        onConfirm={doRevoke}
        tone="danger"
        icon={<Ban className="size-4" />}
        title={`Revoke trust for ${device.alias || device.name}?`}
        confirmLabel="Revoke trust"
        busy={busy === "revoke"}
      >
        <ul className="flex list-disc flex-col gap-1.5 pl-5 text-[13px] leading-relaxed text-fg-muted">
          <li>All {grantCount} active permission grants are removed.</li>
          <li>Mirror sessions for this device are stopped immediately.</li>
          <li>
            {isLink
              ? "The Link session is closed and this peer must pair again."
              : "Reconnecting over ADB will not restore trust automatically; only this explicit action can after reconnecting."}
          </li>
        </ul>
      </ConfirmDialog>

      <ConfirmDialog
        open={confirmRemove}
        onClose={() => setConfirmRemove(false)}
        onConfirm={doRemove}
        tone="danger"
        icon={<Trash className="size-4" />}
        title={`Remove ${device.alias || device.name}?`}
        confirmLabel="Remove device"
        busy={busy === "remove"}
      >
        <p className="text-[13px] leading-relaxed text-fg-muted">
          The stored record, trust state and permissions for <span className="font-mono text-[12px]">{device.id}</span> are
          deleted. Active sessions are closed. No files on the device are touched.
        </p>
      </ConfirmDialog>
    </>
  );
}

function InfoRow({
  label,
  children,
  action,
  mono,
  className,
}: {
  label: string;
  children: React.ReactNode;
  action?: React.ReactNode;
  mono?: boolean;
  className?: string;
}) {
  return (
    <div className={cn("flex items-start justify-between gap-2 bg-surface px-3.5 py-2.5", className)}>
      <div className="min-w-0 flex-1">
        <p className="text-[10.5px] font-bold uppercase tracking-[0.1em] text-fg-subtle">{label}</p>
        <div className={cn("mt-0.5 text-[13px] text-fg", mono && "font-mono text-[12px]")}>{children}</div>
      </div>
      {action ? <div className="mt-0.5 shrink-0">{action}</div> : null}
    </div>
  );
}

function TelemetryTile({
  icon: Icon,
  label,
  value,
  sub,
  valueClass,
}: {
  icon: typeof Wifi;
  label: string;
  value: string;
  sub: string;
  valueClass?: string;
}) {
  return (
    <div className="rounded-xl border border-line bg-surface-2/40 px-3.5 py-3">
      <div className="flex items-center gap-1.5 text-[10.5px] font-bold uppercase tracking-[0.1em] text-fg-subtle">
        <Icon className="size-3.5" />
        {label}
      </div>
      <p className={cn("mt-1 text-lg font-extrabold leading-tight tracking-[-0.02em] text-fg", valueClass)}>{value}</p>
      <p className="mt-0.5 flex items-center gap-1 truncate text-[11px] text-fg-muted">
        {valueClass === "text-success" || valueClass === "text-warning" ? <StatusDot tone={valueClass === "text-success" ? "success" : "warning"} /> : null}
        {sub}
      </p>
    </div>
  );
}
