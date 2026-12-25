import * as React from "react";
import {
  Activity,
  CheckCircle2,
  Download,
  Gauge,
  Package,
  Play,
  RefreshCw,
  ScrollText,
  ShieldAlert,
  Terminal,
  Trash2,
  XCircle,
} from "lucide-react";
import { api, errorText } from "@/lib/api";
import { useAppStore } from "@/store/app";
import { formatTime } from "@/lib/format";
import { pickFile, pickSavePath } from "@/lib/dialogs";
import type { AppInfo, DevAction, DeviceDiagnostics, LatencyResult, LogcatResult } from "@/lib/types";
import { PageBody, PageHeader } from "@/components/layout/PageHeader";
import { DeviceSelect } from "@/components/DeviceSelect";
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
  Tabs,
} from "@/components/ui/primitives";

type TabId = "diagnostics" | "logcat" | "apps" | "approvals";

export default function DeveloperConsolePage() {
  const devices = useAppStore((s) => s.devices);
  const devApprovals = useAppStore((s) => s.devApprovals);
  const setDevApprovals = useAppStore((s) => s.setDevApprovals);
  const pushToast = useAppStore((s) => s.pushToast);

  const [tab, setTab] = React.useState<TabId>("diagnostics");
  const [deviceId, setDeviceId] = React.useState<string>(() => {
    const online = devices.find((d) => d.online && d.serial);
    return online?.id ?? devices[0]?.id ?? "";
  });
  const [diagnostics, setDiagnostics] = React.useState<DeviceDiagnostics | null>(null);
  const [latency, setLatency] = React.useState<LatencyResult | null>(null);
  const [logcat, setLogcat] = React.useState<LogcatResult | null>(null);
  const [logFilter, setLogFilter] = React.useState("");
  const [logLines, setLogLines] = React.useState(200);
  const [apps, setApps] = React.useState<AppInfo[]>([]);
  const [includeSystem, setIncludeSystem] = React.useState(false);
  const [appSearch, setAppSearch] = React.useState("");
  const [busy, setBusy] = React.useState<string | null>(null);

  const selectedDevice = devices.find((d) => d.id === deviceId) ?? null;
  const pendingCount = devApprovals.filter((a) => a.decision === "pending").length;

  React.useEffect(() => {
    if (!deviceId && devices.length > 0) {
      const next = devices.find((d) => d.online && d.serial) ?? devices[0];
      if (next) setDeviceId(next.id);
    }
  }, [deviceId, devices]);

  const loadDiagnostics = async () => {
    if (!selectedDevice) return;
    setBusy("diag");
    try {
      const diag = await api.devDeviceDiagnostics(selectedDevice.id);
      setDiagnostics(diag);
    } catch (e) {
      pushToast({ kind: "error", title: "Diagnostics failed", message: errorText(e) });
    } finally {
      setBusy(null);
    }
  };

  const measureLatency = async () => {
    if (!selectedDevice) return;
    setBusy("latency");
    try {
      const res = await api.devMeasureLatency(selectedDevice.id, 5);
      setLatency(res);
    } catch (e) {
      pushToast({ kind: "error", title: "Latency check failed", message: errorText(e) });
    } finally {
      setBusy(null);
    }
  };

  const exportReport = async () => {
    if (!selectedDevice) return;
    const defaultPath = await api.defaultSavePath("report", `${selectedDevice.name}-diagnostics.json`).catch(() => undefined);
    const outPath = await pickSavePath("Export diagnostic report", defaultPath, [{ name: "JSON", extensions: ["json"] }]);
    if (!outPath) return;
    setBusy("export");
    try {
      const saved = await api.devExportReport(selectedDevice.id, outPath);
      pushToast({ kind: "success", title: "Report exported", message: saved });
    } catch (e) {
      pushToast({ kind: "error", title: "Export failed", message: errorText(e) });
    } finally {
      setBusy(null);
    }
  };

  const loadLogcat = async () => {
    if (!selectedDevice) return;
    setBusy("logcat");
    try {
      const res = await api.devLogcat(selectedDevice.id, logLines, logFilter || null);
      setLogcat(res);
    } catch (e) {
      pushToast({ kind: "error", title: "Logcat failed", message: errorText(e) });
    } finally {
      setBusy(null);
    }
  };

  const loadApps = async () => {
    if (!selectedDevice) return;
    setBusy("apps");
    try {
      const list = await api.devListApps(selectedDevice.id, includeSystem);
      setApps(list);
    } catch (e) {
      pushToast({ kind: "error", title: "Could not list apps", message: errorText(e) });
    } finally {
      setBusy(null);
    }
  };

  const requestAction = async (action: DevAction) => {
    if (!selectedDevice) return;
    setBusy("request");
    try {
      const approval = await api.devRequestApproval(selectedDevice.id, action);
      setDevApprovals([approval, ...devApprovals.filter((a) => a.id !== approval.id)]);
      setTab("approvals");
      pushToast({ kind: "info", title: "Approval requested", message: approval.summary });
    } catch (e) {
      pushToast({ kind: "error", title: "Request failed", message: errorText(e) });
    } finally {
      setBusy(null);
    }
  };

  const handleInstallApk = async () => {
    const apk = await pickFile("Select APK to install", [{ name: "Android Package", extensions: ["apk"] }]);
    if (!apk) return;
    await requestAction({ type: "install_apk", localPath: apk });
  };

  const respondApproval = async (id: string, approve: boolean) => {
    setBusy(id);
    try {
      const updated = await api.devRespondApproval(id, approve);
      setDevApprovals(devApprovals.map((a) => (a.id === updated.id ? updated : a)));
    } catch (e) {
      pushToast({ kind: "error", title: "Approval update failed", message: errorText(e) });
    } finally {
      setBusy(null);
    }
  };

  const executeApproval = async (id: string) => {
    setBusy(id);
    try {
      const result = await api.devExecute(id);
      const list = await api.devListApprovals();
      setDevApprovals(list);
      pushToast({ kind: "success", title: "Action executed", message: result.summary });
    } catch (e) {
      pushToast({ kind: "error", title: "Execution failed", message: errorText(e) });
    } finally {
      setBusy(null);
    }
  };

  const filteredApps = React.useMemo(() => {
    const q = appSearch.trim().toLowerCase();
    if (!q) return apps;
    return apps.filter((a) => a.package.toLowerCase().includes(q));
  }, [appSearch, apps]);

  return (
    <PageBody>
      <PageHeader
        icon={Terminal}
        title="Developer Console"
        description="Device diagnostics, latency checks, Logcat capture, app manager, APK installs, and an approval queue for privileged operations."
        actions={
          <Button variant="secondary" size="sm" loading={busy === "export"} disabled={!selectedDevice} onClick={() => void exportReport()}>
            <Download />
            Export report
          </Button>
        }
      />

      <Card className="p-4">
        <div className="flex flex-wrap items-end justify-between gap-3">
          <Field label="Target ADB device" className="min-w-[260px] flex-1 max-w-md">
            <DeviceSelect devices={devices} value={deviceId} onChange={setDeviceId} />
          </Field>
          <HonestNote className="max-w-md">
            MIRRORA never silently runs arbitrary shell commands. Privileged actions require an explicit approval step.
          </HonestNote>
        </div>
      </Card>

      <Tabs
        value={tab}
        onChange={(v) => setTab(v as TabId)}
        items={[
          { id: "diagnostics", label: "Diagnostics" },
          { id: "logcat", label: "Logcat" },
          { id: "apps", label: "App manager" },
          { id: "approvals", label: "Approvals", count: pendingCount || undefined },
        ]}
      />

      {tab === "diagnostics" ? (
        <div className="flex flex-col gap-4">
          <div className="flex flex-wrap gap-2">
            <Button variant="primary" size="sm" loading={busy === "diag"} disabled={!selectedDevice?.online} onClick={() => void loadDiagnostics()}>
              <Activity />
              Run diagnostics
            </Button>
            <Button variant="secondary" size="sm" loading={busy === "latency"} disabled={!selectedDevice?.online} onClick={() => void measureLatency()}>
              <Gauge />
              Measure ADB latency
            </Button>
          </div>

          {latency ? (
            <Card className="p-4">
              <CardHeader title="ADB round-trip latency" description={latency.note} />
              <div className="mt-3 grid grid-cols-3 gap-3 text-center">
                <div className="rounded-xl border border-line bg-surface-2 p-3">
                  <div className="text-[11px] font-bold uppercase tracking-[0.08em] text-fg-subtle">Min</div>
                  <div className="mt-1 text-lg font-extrabold text-fg">{latency.minMs.toFixed(1)} ms</div>
                </div>
                <div className="rounded-xl border border-line bg-surface-2 p-3">
                  <div className="text-[11px] font-bold uppercase tracking-[0.08em] text-fg-subtle">Avg</div>
                  <div className="mt-1 text-lg font-extrabold text-primary-strong">{latency.avgMs.toFixed(1)} ms</div>
                </div>
                <div className="rounded-xl border border-line bg-surface-2 p-3">
                  <div className="text-[11px] font-bold uppercase tracking-[0.08em] text-fg-subtle">Max</div>
                  <div className="mt-1 text-lg font-extrabold text-fg">{latency.maxMs.toFixed(1)} ms</div>
                </div>
              </div>
            </Card>
          ) : null}

          {diagnostics ? (
            <Card className="overflow-hidden">
              <CardHeader title="Device & network snapshot" description={diagnostics.note} />
              <div className="grid gap-4 p-4 md:grid-cols-2">
                <div className="flex flex-col gap-1.5 text-xs">
                  <p><span className="text-fg-subtle">Model:</span> <strong className="text-fg">{diagnostics.device.model ?? "—"}</strong></p>
                  <p><span className="text-fg-subtle">Android:</span> <strong className="text-fg">{diagnostics.device.androidVersion ?? "—"} (SDK {diagnostics.device.sdk ?? "—"})</strong></p>
                  <p><span className="text-fg-subtle">ABI:</span> <strong className="text-fg">{diagnostics.device.abi ?? "—"}</strong></p>
                  <p>
                    <span className="text-fg-subtle">Screen:</span>{" "}
                    <strong className="text-fg">
                      {diagnostics.device.screen
                        ? `${diagnostics.device.screen.width}×${diagnostics.device.screen.height} @ ${diagnostics.device.screen.densityDpi} dpi`
                        : "—"}
                    </strong>
                  </p>
                </div>
                <div className="flex flex-col gap-1 text-xs">
                  {Object.entries(diagnostics.network).length === 0 ? (
                    <p className="text-fg-muted">No network interfaces reported.</p>
                  ) : (
                    Object.entries(diagnostics.network).map(([k, v]) => (
                      <p key={k} className="break-all">
                        <span className="font-mono text-fg-subtle">{k}:</span> <span className="font-mono text-fg">{v}</span>
                      </p>
                    ))
                  )}
                </div>
              </div>
            </Card>
          ) : (
            <Card>
              <EmptyState
                icon={Activity}
                title="No diagnostics loaded yet"
                description="Select an online ADB device and click Run diagnostics to inspect hardware and network state."
              />
            </Card>
          )}
        </div>
      ) : null}

      {tab === "logcat" ? (
        <div className="flex flex-col gap-4">
          <Card className="p-4">
            <div className="grid gap-3 sm:grid-cols-[minmax(0,1fr)_120px_auto] sm:items-end">
              <Field label="Filter (tag or text)">
                <Input value={logFilter} onChange={(e) => setLogFilter(e.target.value)} placeholder="e.g. ActivityManager" />
              </Field>
              <Field label="Line limit">
                <Input
                  type="number"
                  min={20}
                  max={2000}
                  value={logLines}
                  onChange={(e) => setLogLines(Math.max(20, Math.min(2000, Number(e.target.value) || 200)))}
                />
              </Field>
              <Button variant="primary" size="sm" loading={busy === "logcat"} disabled={!selectedDevice?.online} onClick={() => void loadLogcat()}>
                <ScrollText />
                Fetch logcat
              </Button>
            </div>
          </Card>

          <Card className="overflow-hidden">
            {logcat ? (
              <pre className="max-h-[480px] overflow-auto bg-bg p-4 font-mono text-[11px] leading-relaxed text-fg-muted">
                {logcat.text || "(no matching log lines)"}
              </pre>
            ) : (
              <EmptyState
                icon={ScrollText}
                title="Logcat buffer not captured"
                description="Fetch the recent device logcat buffer using the controls above."
              />
            )}
          </Card>
        </div>
      ) : null}

      {tab === "apps" ? (
        <div className="flex flex-col gap-4">
          <Card className="p-4">
            <div className="flex flex-wrap items-end justify-between gap-3">
              <div className="flex flex-wrap items-end gap-3">
                <Field label="Search packages" className="min-w-[220px]">
                  <Input value={appSearch} onChange={(e) => setAppSearch(e.target.value)} placeholder="com.example" />
                </Field>
                <label className="flex items-center gap-1.5 pb-2 text-xs text-fg-muted">
                  <input
                    type="checkbox"
                    checked={includeSystem}
                    onChange={(e) => setIncludeSystem(e.target.checked)}
                    className="accent-primary"
                  />
                  Include system apps
                </label>
                <Button variant="secondary" size="sm" loading={busy === "apps"} disabled={!selectedDevice?.online} onClick={() => void loadApps()}>
                  <RefreshCw />
                  Load apps
                </Button>
              </div>
              <Button variant="primary" size="sm" disabled={!selectedDevice?.online} onClick={() => void handleInstallApk()}>
                <Package />
                Install APK
              </Button>
            </div>
          </Card>

          <Card className="overflow-hidden">
            {filteredApps.length === 0 ? (
              <EmptyState
                icon={Package}
                title="No packages loaded"
                description="Click Load apps to list installed packages on the selected ADB device."
              />
            ) : (
              <div className="divide-y divide-line/60">
                {filteredApps.map((app) => (
                  <div key={app.package} className="flex flex-wrap items-center justify-between gap-2 px-4 py-2.5">
                    <div className="min-w-0">
                      <div className="flex items-center gap-2">
                        <span className="truncate font-mono text-xs font-bold text-fg">{app.package}</span>
                        {app.isSystem ? <Badge tone="muted">system</Badge> : null}
                      </div>
                      {app.apkPath ? <p className="truncate text-[11px] text-fg-subtle">{app.apkPath}</p> : null}
                    </div>
                    <div className="flex items-center gap-1">
                      <Button variant="ghost" size="sm" onClick={() => void requestAction({ type: "launch_app", package: app.package })}>
                        <Play />
                        Launch
                      </Button>
                      <Button variant="ghost" size="sm" onClick={() => void requestAction({ type: "force_stop", package: app.package })}>
                        Force stop
                      </Button>
                      <Button variant="ghost" size="sm" onClick={() => void requestAction({ type: "uninstall", package: app.package })}>
                        <Trash2 className="text-danger" />
                      </Button>
                    </div>
                  </div>
                ))}
              </div>
            )}
          </Card>
        </div>
      ) : null}

      {tab === "approvals" ? (
        <div className="flex flex-col gap-3">
          <Alert tone="warning" title="Explicit approval gate">
            App installs, launches, force-stops, and uninstalls require approval before execution.
          </Alert>
          {devApprovals.length === 0 ? (
            <Card>
              <EmptyState
                icon={ShieldAlert}
                title="No privileged requests"
                description="When you request an APK install or package action, it will appear here for explicit approval."
              />
            </Card>
          ) : (
            devApprovals.map((item) => (
              <Card key={item.id} className="flex flex-wrap items-center justify-between gap-3 p-4">
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="text-sm font-bold text-fg">{item.summary}</span>
                    <Badge
                      tone={
                        item.risk === "destructive" || item.risk === "high"
                          ? "danger"
                          : item.risk === "moderate"
                            ? "warning"
                            : "info"
                      }
                    >
                      {item.risk}
                    </Badge>
                    <Badge
                      tone={
                        item.decision === "approved" || item.decision === "used"
                          ? "success"
                          : item.decision === "pending"
                            ? "warning"
                            : "muted"
                      }
                    >
                      {item.decision}
                    </Badge>
                  </div>
                  <p className="mt-1 text-xs text-fg-muted">
                    {item.deviceName} · {item.detail} · {formatTime(item.createdAt)}
                  </p>
                </div>
                <div className="flex items-center gap-1.5">
                  {item.decision === "pending" ? (
                    <>
                      <Button variant="secondary" size="sm" loading={busy === item.id} onClick={() => void respondApproval(item.id, false)}>
                        <XCircle />
                        Deny
                      </Button>
                      <Button variant="primary" size="sm" loading={busy === item.id} onClick={() => void respondApproval(item.id, true)}>
                        <CheckCircle2 />
                        Approve
                      </Button>
                    </>
                  ) : null}
                  {item.decision === "approved" ? (
                    <Button variant="primary" size="sm" loading={busy === item.id} onClick={() => void executeApproval(item.id)}>
                      <Play />
                      Execute
                    </Button>
                  ) : null}
                </div>
              </Card>
            ))
          )}
        </div>
      ) : null}
    </PageBody>
  );
}
