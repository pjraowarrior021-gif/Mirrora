import * as React from "react";
import {
  Download,
  History,
  Play,
  Plus,
  RefreshCw,
  Save,
  Trash2,
  Upload,
  Workflow as WorkflowIcon,
} from "lucide-react";
import { api, errorText } from "@/lib/api";
import { useAppStore } from "@/store/app";
import { formatTime } from "@/lib/format";
import { WORKFLOW_PAGES } from "@/lib/constants";
import {
  ACTION_TYPES,
  CONDITION_TYPES,
  DEVICE_KIND_OPTIONS,
  PERMISSION_OPTIONS,
  TRIGGER_TYPES,
  actionLabel,
  blankWorkflow,
  conditionLabel,
  newAction,
  normalizeWorkflow,
  triggerLabel,
  validateWorkflow,
  workflowSummary,
} from "@/lib/workflow";
import type { Action, Condition, DeviceKind, PermissionId, Trigger, Workflow } from "@/lib/types";
import { PageBody, PageHeader } from "@/components/layout/PageHeader";
import { DeviceSelect } from "@/components/DeviceSelect";
import { Button } from "@/components/ui/button";
import { ConfirmDialog, Dialog } from "@/components/ui/dialog";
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
  Switch,
  Tabs,
  Textarea,
} from "@/components/ui/primitives";

type TabId = "workflows" | "runs" | "templates";

export default function AutomationStudioPage() {
  const workflows = useAppStore((s) => s.workflows);
  const setWorkflows = useAppStore((s) => s.setWorkflows);
  const workflowRuns = useAppStore((s) => s.workflowRuns);
  const setWorkflowRuns = useAppStore((s) => s.setWorkflowRuns);
  const devices = useAppStore((s) => s.devices);
  const profiles = useAppStore((s) => s.profiles);
  const settings = useAppStore((s) => s.settings);
  const updateSettings = useAppStore((s) => s.updateSettings);
  const pushToast = useAppStore((s) => s.pushToast);

  const [tab, setTab] = React.useState<TabId>("workflows");
  const [templates, setTemplates] = React.useState<Workflow[]>([]);
  const [editing, setEditing] = React.useState<Workflow | null>(null);
  const [deleteTarget, setDeleteTarget] = React.useState<Workflow | null>(null);
  const [runDeviceId, setRunDeviceId] = React.useState<string>("");
  const [importOpen, setImportOpen] = React.useState(false);
  const [importJson, setImportJson] = React.useState("");
  const [exportJson, setExportJson] = React.useState<string | null>(null);
  const [busyId, setBusyId] = React.useState<string | null>(null);

  React.useEffect(() => {
    if (tab === "templates" && templates.length === 0) {
      api
        .getWorkflowTemplates()
        .then(setTemplates)
        .catch(() => undefined);
    }
  }, [tab, templates.length]);

  const refresh = async () => {
    try {
      const [wfs, runs] = await Promise.all([api.listWorkflows(), api.listWorkflowRuns(50)]);
      setWorkflows(wfs);
      setWorkflowRuns(runs);
    } catch (e) {
      pushToast({ kind: "error", title: "Could not refresh automation data", message: errorText(e) });
    }
  };

  const handleSave = async () => {
    if (!editing) return;
    const normalized = normalizeWorkflow(editing);
    const check = validateWorkflow(normalized);
    if (!check.ok) {
      pushToast({ kind: "error", title: "Invalid workflow", message: check.errors[0] });
      return;
    }
    setBusyId("save");
    try {
      const saved = await api.saveWorkflow(normalized);
      setWorkflows([saved, ...workflows.filter((w) => w.id !== saved.id)]);
      setEditing(null);
      pushToast({ kind: "success", title: "Workflow saved", message: saved.name });
    } catch (e) {
      pushToast({ kind: "error", title: "Save failed", message: errorText(e) });
    } finally {
      setBusyId(null);
    }
  };

  const handleToggle = async (wf: Workflow, enabled: boolean) => {
    setBusyId(wf.id);
    try {
      const updated = await api.toggleWorkflow(wf.id, enabled);
      setWorkflows(workflows.map((w) => (w.id === updated.id ? updated : w)));
    } catch (e) {
      pushToast({ kind: "error", title: "Could not toggle workflow", message: errorText(e) });
    } finally {
      setBusyId(null);
    }
  };

  const handleRun = async (wf: Workflow) => {
    setBusyId(`run-${wf.id}`);
    try {
      const run = await api.runWorkflow(wf.id, runDeviceId || null);
      setWorkflowRuns([run, ...workflowRuns.filter((r) => r.id !== run.id)]);
      pushToast({
        kind: run.status === "completed" ? "success" : "warning",
        title: `Workflow ${run.status}`,
        message: wf.name,
      });
    } catch (e) {
      pushToast({ kind: "error", title: "Run failed", message: errorText(e) });
    } finally {
      setBusyId(null);
    }
  };

  const handleDelete = async () => {
    if (!deleteTarget) return;
    try {
      await api.deleteWorkflow(deleteTarget.id);
      setWorkflows(workflows.filter((w) => w.id !== deleteTarget.id));
      pushToast({ kind: "info", title: "Workflow deleted", message: deleteTarget.name });
    } catch (e) {
      pushToast({ kind: "error", title: "Delete failed", message: errorText(e) });
    } finally {
      setDeleteTarget(null);
    }
  };

  const handleExport = async (wf: Workflow) => {
    try {
      const json = await api.exportWorkflow(wf.id);
      setExportJson(json);
    } catch (e) {
      pushToast({ kind: "error", title: "Export failed", message: errorText(e) });
    }
  };

  const handleImport = async () => {
    if (!importJson.trim()) return;
    setBusyId("import");
    try {
      const imported = await api.importWorkflow(importJson);
      setWorkflows([imported, ...workflows.filter((w) => w.id !== imported.id)]);
      setImportOpen(false);
      setImportJson("");
      pushToast({ kind: "success", title: "Workflow imported", message: imported.name });
    } catch (e) {
      pushToast({ kind: "error", title: "Import failed", message: errorText(e) });
    } finally {
      setBusyId(null);
    }
  };

  const validation = editing ? validateWorkflow(editing) : null;

  return (
    <PageBody>
      <PageHeader
        icon={WorkflowIcon}
        title="Automation Studio"
        description="Build trigger-condition-action workflows with permission checks, reusable templates, JSON import/export, and execution history."
        actions={
          <div className="flex flex-wrap items-center gap-2">
            <label className="flex items-center gap-2 rounded-xl border border-line bg-surface px-3 py-1.5 text-xs font-semibold text-fg">
              <span>Engine</span>
              <Switch
                checked={settings.automationEnabled}
                onCheckedChange={(checked) => void updateSettings({ automationEnabled: checked })}
              />
            </label>
            <Button variant="secondary" size="sm" onClick={() => setImportOpen(true)}>
              <Upload />
              Import
            </Button>
            <Button variant="secondary" size="sm" onClick={() => void refresh()}>
              <RefreshCw />
              Refresh
            </Button>
            <Button variant="primary" size="sm" onClick={() => setEditing(blankWorkflow())}>
              <Plus />
              New workflow
            </Button>
          </div>
        }
      />

      <Tabs
        value={tab}
        onChange={(v) => setTab(v as TabId)}
        items={[
          { id: "workflows", label: "Workflows", count: workflows.length || undefined },
          { id: "runs", label: "Execution history", count: workflowRuns.length || undefined },
          { id: "templates", label: "Templates" },
        ]}
      />

      {tab === "workflows" ? (
        <div className="flex flex-col gap-4">
          <Card className="p-4">
            <div className="flex flex-wrap items-end justify-between gap-3">
              <Field label="Target device for manual runs" className="min-w-[260px] flex-1 max-w-md">
                <DeviceSelect devices={devices} value={runDeviceId} onChange={setRunDeviceId} allowAll allLabel="Use default / none" />
              </Field>
              <HonestNote className="max-w-md">
                Automation never bypasses device trust, privacy lock, or explicit permissions.
              </HonestNote>
            </div>
          </Card>

          {workflows.length === 0 ? (
            <Card>
              <EmptyState
                icon={WorkflowIcon}
                title="No workflows yet"
                description="Create a workflow or start from a reusable template to automate trusted device connections."
                action={
                  <Button variant="primary" size="sm" onClick={() => setEditing(blankWorkflow())}>
                    <Plus />
                    Create workflow
                  </Button>
                }
              />
            </Card>
          ) : (
            <div className="grid gap-3 md:grid-cols-2">
              {workflows.map((wf) => (
                <Card key={wf.id} className="flex flex-col justify-between gap-3 p-4">
                  <div>
                    <div className="flex items-start justify-between gap-3">
                      <div className="min-w-0">
                        <h3 className="truncate text-sm font-bold text-fg">{wf.name}</h3>
                        {wf.description ? (
                          <p className="mt-0.5 line-clamp-2 text-xs text-fg-muted">{wf.description}</p>
                        ) : null}
                      </div>
                      <Switch
                        checked={wf.enabled}
                        disabled={busyId === wf.id}
                        onCheckedChange={(checked) => void handleToggle(wf, checked)}
                      />
                    </div>
                    <p className="mt-2.5 text-xs font-medium text-fg-muted">
                      {workflowSummary(wf, devices, profiles)}
                    </p>
                    <div className="mt-2 flex flex-wrap gap-1.5">
                      <Badge tone="primary">{triggerLabel(wf.trigger)}</Badge>
                      <Badge tone="muted">{wf.conditions.length} conditions</Badge>
                      <Badge tone="muted">{wf.actions.length} actions</Badge>
                    </div>
                  </div>
                  <div className="flex flex-wrap items-center justify-end gap-1.5 border-t border-line/60 pt-3">
                    <Button variant="secondary" size="sm" loading={busyId === `run-${wf.id}`} onClick={() => void handleRun(wf)}>
                      <Play />
                      Run
                    </Button>
                    <Button variant="ghost" size="sm" onClick={() => setEditing(structuredClone(wf))}>
                      Edit
                    </Button>
                    <Button variant="ghost" size="sm" onClick={() => void handleExport(wf)}>
                      <Download />
                    </Button>
                    <Button variant="ghost" size="sm" onClick={() => setDeleteTarget(wf)}>
                      <Trash2 className="text-danger" />
                    </Button>
                  </div>
                </Card>
              ))}
            </div>
          )}
        </div>
      ) : null}

      {tab === "runs" ? (
        <Card className="overflow-hidden">
          <CardHeader title="Execution history" description="Recent manual and event-triggered runs." />
          {workflowRuns.length === 0 ? (
            <EmptyState
              icon={History}
              title="No workflow runs yet"
              description="Run a workflow manually or trigger it when a trusted device connects."
            />
          ) : (
            <div className="divide-y divide-line/60">
              {workflowRuns.map((run) => (
                <div key={run.id} className="px-4 py-3">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="text-sm font-bold text-fg">{run.workflowName}</span>
                      <Badge tone={run.status === "completed" ? "success" : run.status === "skipped" ? "warning" : "danger"}>
                        {run.status}
                      </Badge>
                      <span className="text-xs text-fg-muted">{run.trigger}</span>
                    </div>
                    <span className="text-[11px] text-fg-subtle">{formatTime(run.startedAt)}</span>
                  </div>
                  {run.error ? <p className="mt-1 text-xs font-semibold text-danger">{run.error}</p> : null}
                  {run.steps.length > 0 ? (
                    <div className="mt-2 flex flex-col gap-1 border-l border-line pl-3">
                      {run.steps.map((step, i) => (
                        <div key={i} className="flex items-center gap-2 text-xs text-fg-muted">
                          <Badge tone={step.status === "ok" || step.status === "completed" ? "success" : "muted"}>
                            {step.status}
                          </Badge>
                          <span className="font-semibold text-fg">{step.action}</span>
                          <span className="truncate">{step.detail}</span>
                        </div>
                      ))}
                    </div>
                  ) : null}
                </div>
              ))}
            </div>
          )}
        </Card>
      ) : null}

      {tab === "templates" ? (
        <div className="grid gap-3 md:grid-cols-2">
          {templates.map((tpl) => (
            <Card key={tpl.id} className="flex flex-col justify-between gap-3 p-4">
              <div>
                <h3 className="text-sm font-bold text-fg">{tpl.name}</h3>
                <p className="mt-1 text-xs text-fg-muted">{tpl.description}</p>
                <div className="mt-2 flex flex-wrap gap-1.5">
                  <Badge tone="primary">{triggerLabel(tpl.trigger)}</Badge>
                  {tpl.conditions.map((c, idx) => (
                    <Badge key={idx} tone="muted">{conditionLabel(c)}</Badge>
                  ))}
                </div>
              </div>
              <div className="flex justify-end border-t border-line/60 pt-3">
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => {
                    setEditing({ ...structuredClone(tpl), id: "", enabled: false });
                  }}
                >
                  <Plus />
                  Use template
                </Button>
              </div>
            </Card>
          ))}
        </div>
      ) : null}

      {/* Editor Dialog */}
      <Dialog
        open={Boolean(editing)}
        onClose={() => setEditing(null)}
        title={editing?.id ? "Edit workflow" : "New workflow"}
        description="Define when this workflow runs, what must be true, and which actions it performs."
        size="lg"
      >
        {editing ? (
          <div className="flex flex-col gap-4">
            <div className="grid gap-3 sm:grid-cols-2">
              <Field label="Name">
                <Input
                  value={editing.name}
                  onChange={(e) => setEditing({ ...editing, name: e.target.value })}
                  placeholder="Workspace ready"
                />
              </Field>
              <Field label="Trigger">
                <Select
                  value={editing.trigger.type}
                  onChange={(e) => setEditing({ ...editing, trigger: { type: e.target.value } as Trigger })}
                >
                  {TRIGGER_TYPES.map((t) => (
                    <option key={t.type} value={t.type}>
                      {t.label}
                    </option>
                  ))}
                </Select>
              </Field>
            </div>
            <Field label="Description">
              <Input
                value={editing.description}
                onChange={(e) => setEditing({ ...editing, description: e.target.value })}
                placeholder="Optional description of what this workflow does"
              />
            </Field>

            {/* Conditions */}
            <div className="rounded-xl border border-line bg-surface-2/40 p-3">
              <div className="mb-2 flex items-center justify-between">
                <span className="text-xs font-bold uppercase tracking-[0.08em] text-fg-subtle">Conditions</span>
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() =>
                    setEditing({
                      ...editing,
                      conditions: [...editing.conditions, { type: "device_trusted" }],
                    })
                  }
                >
                  <Plus />
                  Add condition
                </Button>
              </div>
              {editing.conditions.length === 0 ? (
                <p className="text-xs text-fg-muted">No extra conditions. Still respects global security and permissions.</p>
              ) : (
                <div className="flex flex-col gap-2">
                  {editing.conditions.map((cond, idx) => (
                    <div key={idx} className="flex flex-wrap items-center gap-2">
                      <Select
                        className="flex-1 min-w-[180px]"
                        value={cond.type}
                        onChange={(e) => {
                          const t = e.target.value as Condition["type"];
                          const next: Condition =
                            t === "permission_granted"
                              ? { type: "permission_granted", permission: "screen_view" }
                              : t === "device_is_kind"
                                ? { type: "device_is_kind", kind: "android_phone" }
                                : { type: t };
                          setEditing({
                            ...editing,
                            conditions: editing.conditions.map((c, i) => (i === idx ? next : c)),
                          });
                        }}
                      >
                        {CONDITION_TYPES.map((c) => (
                          <option key={c.type} value={c.type}>
                            {c.label}
                          </option>
                        ))}
                      </Select>
                      {cond.type === "permission_granted" ? (
                        <Select
                          className="w-[180px]"
                          value={cond.permission}
                          onChange={(e) =>
                            setEditing({
                              ...editing,
                              conditions: editing.conditions.map((c, i) =>
                                i === idx ? { type: "permission_granted", permission: e.target.value as PermissionId } : c,
                              ),
                            })
                          }
                        >
                          {PERMISSION_OPTIONS.map((p) => (
                            <option key={p.value} value={p.value}>
                              {p.label}
                            </option>
                          ))}
                        </Select>
                      ) : null}
                      {cond.type === "device_is_kind" ? (
                        <Select
                          className="w-[180px]"
                          value={cond.kind}
                          onChange={(e) =>
                            setEditing({
                              ...editing,
                              conditions: editing.conditions.map((c, i) =>
                                i === idx ? { type: "device_is_kind", kind: e.target.value as DeviceKind } : c,
                              ),
                            })
                          }
                        >
                          {DEVICE_KIND_OPTIONS.map((k) => (
                            <option key={k.value} value={k.value}>
                              {k.label}
                            </option>
                          ))}
                        </Select>
                      ) : null}
                      <Button
                        variant="ghost"
                        size="sm"
                        onClick={() =>
                          setEditing({
                            ...editing,
                            conditions: editing.conditions.filter((_, i) => i !== idx),
                          })
                        }
                      >
                        <Trash2 className="text-danger" />
                      </Button>
                    </div>
                  ))}
                </div>
              )}
            </div>

            {/* Actions */}
            <div className="rounded-xl border border-line bg-surface-2/40 p-3">
              <div className="mb-2 flex items-center justify-between">
                <span className="text-xs font-bold uppercase tracking-[0.08em] text-fg-subtle">Actions</span>
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() =>
                    setEditing({
                      ...editing,
                      actions: [...editing.actions, newAction("notify", profiles[0]?.id)],
                    })
                  }
                >
                  <Plus />
                  Add action
                </Button>
              </div>
              <div className="flex flex-col gap-2">
                {editing.actions.map((act, idx) => (
                  <div key={idx} className="flex flex-col gap-2 rounded-lg border border-line bg-surface p-2.5">
                    <div className="flex items-center gap-2">
                      <Select
                        className="flex-1"
                        value={act.type}
                        onChange={(e) =>
                          setEditing({
                            ...editing,
                            actions: editing.actions.map((a, i) =>
                              i === idx ? newAction(e.target.value as Action["type"], profiles[0]?.id) : a,
                            ),
                          })
                        }
                      >
                        {ACTION_TYPES.map((a) => (
                          <option key={a.type} value={a.type}>
                            {a.label}
                          </option>
                        ))}
                      </Select>
                      <Button
                        variant="ghost"
                        size="sm"
                        onClick={() =>
                          setEditing({
                            ...editing,
                            actions: editing.actions.filter((_, i) => i !== idx),
                          })
                        }
                      >
                        <Trash2 className="text-danger" />
                      </Button>
                    </div>
                    {act.type === "notify" ? (
                      <div className="grid gap-2 sm:grid-cols-2">
                        <Input
                          value={act.title}
                          onChange={(e) =>
                            setEditing({
                              ...editing,
                              actions: editing.actions.map((a, i) =>
                                i === idx ? { ...act, title: e.target.value } : a,
                              ),
                            })
                          }
                          placeholder="Notification title"
                        />
                        <Input
                          value={act.message}
                          onChange={(e) =>
                            setEditing({
                              ...editing,
                              actions: editing.actions.map((a, i) =>
                                i === idx ? { ...act, message: e.target.value } : a,
                              ),
                            })
                          }
                          placeholder="Notification message"
                        />
                      </div>
                    ) : null}
                    {act.type === "open_page" ? (
                      <Select
                        value={act.page}
                        onChange={(e) =>
                          setEditing({
                            ...editing,
                            actions: editing.actions.map((a, i) =>
                              i === idx ? { ...act, page: e.target.value } : a,
                            ),
                          })
                        }
                      >
                        {WORKFLOW_PAGES.map((p) => (
                          <option key={p.id} value={p.id}>
                            {p.label}
                          </option>
                        ))}
                      </Select>
                    ) : null}
                    {act.type === "apply_profile" || act.type === "start_mirror" ? (
                      <Select
                        value={act.profileId ?? ""}
                        onChange={(e) =>
                          setEditing({
                            ...editing,
                            actions: editing.actions.map((a, i) =>
                              i === idx ? { ...act, profileId: e.target.value } : a,
                            ),
                          })
                        }
                      >
                        {profiles.map((p) => (
                          <option key={p.id} value={p.id}>
                            {p.name}
                          </option>
                        ))}
                      </Select>
                    ) : null}
                    <p className="text-[11px] text-fg-subtle">{actionLabel(act, devices, profiles)}</p>
                  </div>
                ))}
              </div>
            </div>

            {validation && !validation.ok ? (
              <Alert tone="danger" title="Fix before saving">{validation.errors.join(" ")}</Alert>
            ) : null}

            <div className="flex items-center justify-between border-t border-line pt-3">
              <label className="flex items-center gap-2 text-xs font-semibold text-fg">
                <Switch
                  checked={editing.enabled}
                  onCheckedChange={(checked) => setEditing({ ...editing, enabled: checked })}
                />
                Enable immediately
              </label>
              <div className="flex items-center gap-2">
                <Button variant="secondary" size="sm" onClick={() => setEditing(null)}>
                  Cancel
                </Button>
                <Button variant="primary" size="sm" loading={busyId === "save"} onClick={() => void handleSave()}>
                  <Save />
                  Save workflow
                </Button>
              </div>
            </div>
          </div>
        ) : null}
      </Dialog>

      {/* Import Dialog */}
      <Dialog
        open={importOpen}
        onClose={() => setImportOpen(false)}
        title="Import workflow JSON"
        description="Paste an exported MIRRORA workflow definition. Imported workflows are validated before saving."
      >
        <div className="flex flex-col gap-3">
          <Textarea
            rows={8}
            value={importJson}
            onChange={(e) => setImportJson(e.target.value)}
            placeholder='{"name": "...", ...}'
            className="font-mono text-xs"
          />
          <div className="flex justify-end gap-2">
            <Button variant="secondary" size="sm" onClick={() => setImportOpen(false)}>
              Cancel
            </Button>
            <Button variant="primary" size="sm" loading={busyId === "import"} disabled={!importJson.trim()} onClick={() => void handleImport()}>
              <Upload />
              Import
            </Button>
          </div>
        </div>
      </Dialog>

      {/* Export Dialog */}
      <Dialog
        open={Boolean(exportJson)}
        onClose={() => setExportJson(null)}
        title="Export workflow JSON"
        description="Copy this JSON to share or back up the workflow."
      >
        <Textarea rows={10} readOnly value={exportJson ?? ""} className="font-mono text-xs" />
      </Dialog>

      <ConfirmDialog
        open={Boolean(deleteTarget)}
        onClose={() => setDeleteTarget(null)}
        title="Delete workflow?"
        description={deleteTarget ? `Permanently delete "${deleteTarget.name}".` : ""}
        confirmLabel="Delete"
        tone="danger"
        onConfirm={() => void handleDelete()}
      />
    </PageBody>
  );
}
