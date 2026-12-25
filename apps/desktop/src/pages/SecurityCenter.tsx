import * as React from "react";
import {
  Download,
  KeyRound,
  Lock,
  RefreshCw,
  ShieldAlert,
  ShieldCheck,
  ShieldOff,
  Square,
  Trash2,
} from "lucide-react";
import { api, errorText } from "@/lib/api";
import { useAppStore } from "@/store/app";
import { engagePrivacyLock } from "@/lib/actions";
import { pickSavePath } from "@/lib/dialogs";
import { formatDateTime, formatFingerprint } from "@/lib/format";
import { PageBody, PageHeader } from "@/components/layout/PageHeader";
import { Button } from "@/components/ui/button";
import { ConfirmDialog } from "@/components/ui/dialog";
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
  Tabs,
} from "@/components/ui/primitives";

type TabId = "overview" | "audit" | "identity";

export default function SecurityCenterPage() {
  const privacy = useAppStore((s) => s.privacy);
  const setPrivacy = useAppStore((s) => s.setPrivacy);
  const identity = useAppStore((s) => s.identity);
  const devices = useAppStore((s) => s.devices);
  const setDevices = useAppStore((s) => s.setDevices);
  const mirrors = useAppStore((s) => s.mirrors);
  const link = useAppStore((s) => s.link);
  const audit = useAppStore((s) => s.audit);
  const setAudit = useAppStore((s) => s.setAudit);
  const pushToast = useAppStore((s) => s.pushToast);

  const [tab, setTab] = React.useState<TabId>("overview");
  const [pinInput, setPinInput] = React.useState("");
  const [query, setQuery] = React.useState("");
  const [severity, setSeverity] = React.useState("");
  const [confirmClear, setConfirmClear] = React.useState(false);
  const [busy, setBusy] = React.useState<string | null>(null);

  const trustedCount = devices.filter((d) => d.trust === "trusted").length;
  const revokedCount = devices.filter((d) => d.trust === "revoked").length;

  const handleSetPin = async () => {
    const trimmed = pinInput.trim();
    if (trimmed.length > 0 && (trimmed.length < 4 || trimmed.length > 64)) {
      pushToast({ kind: "error", title: "Secret length invalid", message: "Use 4–64 characters (digits or passphrase), or leave empty to clear." });
      return;
    }
    setBusy("pin");
    try {
      const updated = await api.privacySetPin(trimmed || null);
      setPrivacy(updated);
      setPinInput("");
      pushToast({ kind: "success", title: trimmed ? "Privacy lock PIN updated" : "Privacy lock PIN cleared" });
    } catch (e) {
      pushToast({ kind: "error", title: "PIN update failed", message: errorText(e) });
    } finally {
      setBusy(null);
    }
  };

  const handleTerminateAll = async () => {
    setBusy("kill");
    try {
      await api.stopAllMirrors();
      for (const s of link.sessions) {
        await api.linkCloseSession(s.id).catch(() => undefined);
      }
      pushToast({ kind: "warning", title: "All active sessions terminated" });
    } catch (e) {
      pushToast({ kind: "error", title: "Could not stop sessions", message: errorText(e) });
    } finally {
      setBusy(null);
    }
  };

  const handleRevokeDevice = async (deviceId: string) => {
    setBusy(deviceId);
    try {
      const updated = await api.revokeDevice(deviceId);
      setDevices(devices.map((d) => (d.id === updated.id ? updated : d)));
      pushToast({ kind: "warning", title: "Device revoked", message: updated.alias || updated.name });
    } catch (e) {
      pushToast({ kind: "error", title: "Revocation failed", message: errorText(e) });
    } finally {
      setBusy(null);
    }
  };

  const refreshAudit = async () => {
    setBusy("audit");
    try {
      const entries = await api.listAudit({
        limit: 300,
        severity: severity || undefined,
        query: query.trim() || undefined,
      });
      setAudit(entries);
    } catch (e) {
      pushToast({ kind: "error", title: "Could not load audit log", message: errorText(e) });
    } finally {
      setBusy(null);
    }
  };

  const exportAudit = async () => {
    const defaultPath = await api.defaultSavePath("audit", "mirrora-audit.json").catch(() => undefined);
    const path = await pickSavePath("Export security audit log", defaultPath, [{ name: "JSON", extensions: ["json"] }]);
    if (!path) return;
    try {
      const out = await api.exportAudit(path);
      pushToast({ kind: "success", title: "Audit log exported", message: out });
    } catch (e) {
      pushToast({ kind: "error", title: "Export failed", message: errorText(e) });
    }
  };

  const clearAudit = async () => {
    try {
      await api.clearAudit();
      setAudit([]);
      pushToast({ kind: "info", title: "Audit log cleared" });
    } catch (e) {
      pushToast({ kind: "error", title: "Clear failed", message: errorText(e) });
    } finally {
      setConfirmClear(false);
    }
  };

  const filteredAudit = React.useMemo(() => {
    const q = query.trim().toLowerCase();
    return audit.filter((entry) => {
      if (severity && entry.severity !== severity) return false;
      if (!q) return true;
      return (
        entry.action.toLowerCase().includes(q) ||
        entry.detail.toLowerCase().includes(q) ||
        entry.category.toLowerCase().includes(q)
      );
    });
  }, [audit, query, severity]);

  return (
    <PageBody>
      <PageHeader
        icon={ShieldCheck}
        title="Security Center"
        description="Zero-trust identity, emergency privacy lock, session termination, device revocation, and local security audit logs."
        actions={
          <div className="flex flex-wrap items-center gap-2">
            <Button variant="secondary" size="sm" loading={busy === "kill"} onClick={() => void handleTerminateAll()}>
              <Square />
              End all sessions
            </Button>
            <Button variant="danger" size="sm" onClick={() => void engagePrivacyLock()}>
              <Lock />
              Emergency Privacy Lock
            </Button>
          </div>
        }
      />

      <Tabs
        value={tab}
        onChange={(v) => setTab(v as TabId)}
        items={[
          { id: "overview", label: "Posture & lock" },
          { id: "audit", label: "Audit log", count: audit.length || undefined },
          { id: "identity", label: "Cryptographic identity" },
        ]}
      />

      {tab === "overview" ? (
        <div className="flex flex-col gap-5">
          <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
            <Card className="p-4">
              <div className="text-[11px] font-bold uppercase tracking-[0.08em] text-fg-subtle">Privacy lock</div>
              <div className="mt-1.5 flex items-center gap-2 text-lg font-extrabold text-fg">
                {privacy.locked ? "Locked" : "Unlocked"}
                <Badge tone={privacy.pinSet ? "success" : "warning"}>{privacy.pinSet ? "PIN set" : "No PIN"}</Badge>
              </div>
            </Card>
            <Card className="p-4">
              <div className="text-[11px] font-bold uppercase tracking-[0.08em] text-fg-subtle">Active sessions</div>
              <div className="mt-1.5 text-lg font-extrabold text-fg">
                {mirrors.length} mirror · {link.sessions.length} Link
              </div>
            </Card>
            <Card className="p-4">
              <div className="text-[11px] font-bold uppercase tracking-[0.08em] text-fg-subtle">Trusted devices</div>
              <div className="mt-1.5 text-lg font-extrabold text-success">{trustedCount}</div>
            </Card>
            <Card className="p-4">
              <div className="text-[11px] font-bold uppercase tracking-[0.08em] text-fg-subtle">Revoked devices</div>
              <div className="mt-1.5 text-lg font-extrabold text-fg-muted">{revokedCount}</div>
            </Card>
          </div>

          <div className="grid gap-5 lg:grid-cols-2">
            <Card className="p-4">
              <CardHeader
                title="Emergency Privacy Lock PIN"
                description="Locks the MIRRORA interface immediately (Ctrl+Shift+L). Stop active sessions with one click above."
              />
              <div className="mt-3 flex flex-wrap items-end gap-2">
                <Field label={privacy.pinSet ? "New PIN / passphrase (empty to remove)" : "Set lock PIN / passphrase"} className="flex-1 min-w-[220px]">
                  <Input
                    type="password"
                    value={pinInput}
                    onChange={(e) => setPinInput(e.target.value)}
                    placeholder="4–64 characters (digits or passphrase)"
                  />
                </Field>
                <Button variant="primary" size="sm" loading={busy === "pin"} onClick={() => void handleSetPin()}>
                  <KeyRound />
                  Save PIN
                </Button>
              </div>
            </Card>

            <Card className="p-4">
              <CardHeader title="Network posture" description="Defaults enforced by MIRRORA's local engine." />
              <ul className="mt-3 flex flex-col gap-2 text-xs text-fg-muted">
                <li className="flex items-center justify-between">
                  <span>Local-network-only default</span>
                  <Badge tone="success">Active</Badge>
                </li>
                <li className="flex items-center justify-between">
                  <span>Automatic UPnP port forwarding</span>
                  <Badge tone="success">Disabled</Badge>
                </li>
                <li className="flex items-center justify-between">
                  <span>Cloud dependency / hidden telemetry</span>
                  <Badge tone="success">None</Badge>
                </li>
                <li className="flex items-center justify-between">
                  <span>Fail-closed authentication</span>
                  <Badge tone="success">Enforced</Badge>
                </li>
              </ul>
            </Card>
          </div>

          <Card className="overflow-hidden">
            <CardHeader title="Trusted & discovered devices" description="Revoke any device to immediately strip trust and block auto-reconnection." />
            {devices.length === 0 ? (
              <EmptyState icon={ShieldOff} title="No devices registered" description="Discovered and paired devices appear here." />
            ) : (
              <div className="divide-y divide-line/60">
                {devices.map((dev) => (
                  <div key={dev.id} className="flex flex-wrap items-center justify-between gap-2 px-4 py-3">
                    <div className="min-w-0">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="truncate text-sm font-bold text-fg">{dev.alias || dev.name}</span>
                        <Badge tone={dev.trust === "trusted" ? "success" : dev.trust === "revoked" ? "danger" : "warning"}>
                          {dev.trust}
                        </Badge>
                      </div>
                      <p className="text-xs text-fg-muted">{dev.trustBasis || dev.transport}</p>
                    </div>
                    {dev.trust !== "revoked" ? (
                      <Button variant="secondary" size="sm" loading={busy === dev.id} onClick={() => void handleRevokeDevice(dev.id)}>
                        <ShieldAlert />
                        Revoke
                      </Button>
                    ) : null}
                  </div>
                ))}
              </div>
            )}
          </Card>
        </div>
      ) : null}

      {tab === "audit" ? (
        <div className="flex flex-col gap-4">
          <Card className="p-4">
            <div className="flex flex-wrap items-end justify-between gap-3">
              <div className="flex flex-wrap items-end gap-2">
                <Field label="Search audit events" className="min-w-[220px]">
                  <Input value={query} onChange={(e) => setQuery(e.target.value)} placeholder="Action, detail, category…" />
                </Field>
                <Field label="Severity" className="w-[150px]">
                  <Select value={severity} onChange={(e) => setSeverity(e.target.value)}>
                    <option value="">All severities</option>
                    <option value="info">Info</option>
                    <option value="warning">Warning</option>
                    <option value="critical">Critical</option>
                  </Select>
                </Field>
                <Button variant="secondary" size="sm" loading={busy === "audit"} onClick={() => void refreshAudit()}>
                  <RefreshCw />
                  Apply
                </Button>
              </div>
              <div className="flex items-center gap-2">
                <Button variant="secondary" size="sm" onClick={() => void exportAudit()}>
                  <Download />
                  Export
                </Button>
                <Button variant="ghost" size="sm" disabled={audit.length === 0} onClick={() => setConfirmClear(true)}>
                  <Trash2 className="text-danger" />
                  Clear
                </Button>
              </div>
            </div>
          </Card>

          <Card className="overflow-hidden">
            {filteredAudit.length === 0 ? (
              <EmptyState icon={ShieldCheck} title="No matching audit events" description="Security and session events are recorded locally in SQLite." />
            ) : (
              <div className="divide-y divide-line/60">
                {filteredAudit.map((entry) => (
                  <div key={entry.id} className="px-4 py-3 text-xs">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <div className="flex flex-wrap items-center gap-2">
                        <Badge tone={entry.severity === "critical" ? "danger" : entry.severity === "warning" ? "warning" : "muted"}>
                          {entry.severity}
                        </Badge>
                        <Badge tone="primary">{entry.category}</Badge>
                        <span className="font-bold text-fg">{entry.action}</span>
                        <span className="text-fg-subtle">by {entry.actor}</span>
                      </div>
                      <span className="text-fg-subtle">{formatDateTime(entry.ts)}</span>
                    </div>
                    <p className="mt-1 break-words text-fg-muted">{entry.detail}</p>
                  </div>
                ))}
              </div>
            )}
          </Card>
        </div>
      ) : null}

      {tab === "identity" ? (
        <div className="flex flex-col gap-4">
          {identity ? (
            <Card className="p-5">
              <CardHeader
                title="Local installation identity"
                description="Used for mutual authentication and certificate pinning over MIRRORA Link."
              />
              <div className="mt-4 flex flex-col gap-3 text-xs">
                <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-line bg-surface-2 p-3">
                  <div>
                    <div className="text-[11px] font-bold uppercase tracking-[0.08em] text-fg-subtle">Fingerprint</div>
                    <div className="mt-1 font-mono text-sm font-bold text-fg">{formatFingerprint(identity.fingerprint)}</div>
                  </div>
                  <CopyButton text={identity.fingerprint} label="Copy" />
                </div>
                <div className="grid gap-3 sm:grid-cols-2">
                  <div><span className="text-fg-subtle">Device ID:</span> <span className="font-mono text-fg">{identity.deviceId}</span></div>
                  <div><span className="text-fg-subtle">Algorithm:</span> <span className="font-semibold text-fg">{identity.algorithm}</span></div>
                  <div><span className="text-fg-subtle">Storage:</span> <span className="font-semibold text-fg">{identity.storage}</span></div>
                  <div><span className="text-fg-subtle">Created:</span> <span className="font-semibold text-fg">{formatDateTime(identity.createdAt)}</span></div>
                </div>
              </div>
            </Card>
          ) : (
            <Alert tone="danger" title="Identity unavailable">
              The local cryptographic identity could not be loaded. Pairing over MIRRORA Link stays disabled until it is available.
            </Alert>
          )}
          <HonestNote>
            MIRRORA never claims to be invulnerable. Review your threat model before exposing any local service on untrusted Wi-Fi networks.
          </HonestNote>
        </div>
      ) : null}

      <ConfirmDialog
        open={confirmClear}
        onClose={() => setConfirmClear(false)}
        title="Clear local security audit log?"
        description="This permanently removes every recorded audit entry from SQLite. Export a copy first if you need to keep records."
        confirmLabel="Clear audit log"
        tone="danger"
        onConfirm={() => void clearAudit()}
      />
    </PageBody>
  );
}
