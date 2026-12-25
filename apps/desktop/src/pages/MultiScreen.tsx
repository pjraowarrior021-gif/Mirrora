import * as React from "react";
import {
  CircleCheck,
  Columns2,
  LayoutGrid,
  MonitorPlay,
  Pencil,
  Play,
  Plus,
  RefreshCw,
  Rows2,
  Smartphone,
  Square,
  Trash,
  TriangleExclamationPoint,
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
  DeviceAvatar,
  EmptyState,
  Field,
  HonestNote,
  Input,
  Segmented,
  Select,
  Stat,
  StatusDot,
  Textarea,
} from "@/components/ui/primitives";
import { ConfirmDialog, Dialog } from "@/components/ui/dialog";
import { deviceKindLabel } from "@/lib/constants";
import { formatDateTime, pluralize } from "@/lib/format";
import { refreshMirrors } from "@/lib/actions";
import type { Device, Space } from "@/lib/types";

type Layout = "grid" | "horizontal" | "vertical";

const LAYOUTS: { value: Layout; label: string; icon: typeof LayoutGrid; description: string }[] = [
  { value: "grid", label: "Grid", icon: LayoutGrid, description: "Tile windows in rows using the column count." },
  { value: "horizontal", label: "Side by side", icon: Columns2, description: "Arrange windows in one horizontal row." },
  { value: "vertical", label: "Stacked", icon: Rows2, description: "Arrange windows in one vertical column." },
];

function blankSpace(profileId: string | null): Space {
  return {
    id: "",
    name: "",
    description: "",
    deviceIds: [],
    layout: "grid",
    columns: 2,
    profileId,
    createdAt: 0,
    updatedAt: 0,
  };
}

function layoutLabel(layout: string, columns: number): string {
  if (layout === "horizontal") return "Side by side";
  if (layout === "vertical") return "Stacked";
  return `Grid · ${columns} ${columns === 1 ? "column" : "columns"}`;
}

function layoutIcon(layout: string) {
  return layout === "horizontal" ? Columns2 : layout === "vertical" ? Rows2 : LayoutGrid;
}

export default function MultiScreenPage() {
  const devices = useAppStore((s) => s.devices);
  const spaces = useAppStore((s) => s.spaces);
  const setSpaces = useAppStore((s) => s.setSpaces);
  const profiles = useAppStore((s) => s.profiles);
  const mirrors = useAppStore((s) => s.mirrors);
  const setMirrors = useAppStore((s) => s.setMirrors);
  const settings = useAppStore((s) => s.settings);
  const pushToast = useAppStore((s) => s.pushToast);

  const [editor, setEditor] = React.useState<{ space: Space; isNew: boolean } | null>(null);
  const [saving, setSaving] = React.useState(false);
  const [formError, setFormError] = React.useState<string | null>(null);
  const [deleting, setDeleting] = React.useState<Space | null>(null);
  const [restoringId, setRestoringId] = React.useState<string | null>(null);
  const [stoppingId, setStoppingId] = React.useState<string | null>(null);
  const [restoreReport, setRestoreReport] = React.useState<{ space: string; started: number; errors: string[] } | null>(null);
  const [refreshing, setRefreshing] = React.useState(false);

  const sortedSpaces = React.useMemo(
    () => [...spaces].sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase())),
    [spaces],
  );

  const doRefresh = async () => {
    setRefreshing(true);
    try {
      const [sp, active] = await Promise.all([api.listSpaces(), api.listActiveMirrors()]);
      setSpaces(sp);
      setMirrors(active);
    } catch (err) {
      pushToast({ kind: "error", title: "Could not refresh spaces", message: errorText(err) });
    } finally {
      setRefreshing(false);
    }
  };

  const openNew = () => {
    setFormError(null);
    setEditor({ space: blankSpace(null), isNew: true });
  };

  const openEdit = (space: Space) => {
    setFormError(null);
    setEditor({ space: { ...space, deviceIds: [...space.deviceIds] }, isNew: false });
  };

  const toggleDevice = (id: string) => {
    if (!editor) return;
    const has = editor.space.deviceIds.includes(id);
    if (has) {
      setEditor({ ...editor, space: { ...editor.space, deviceIds: editor.space.deviceIds.filter((d) => d !== id) } });
    } else if (editor.space.deviceIds.length < 4) {
      setEditor({ ...editor, space: { ...editor.space, deviceIds: [...editor.space.deviceIds, id] } });
    }
  };

  const save = async () => {
    if (!editor) return;
    const name = editor.space.name.trim();
    if (!name) {
      setFormError("Give the space a name.");
      return;
    }
    if (editor.space.deviceIds.length === 0) {
      setFormError("Choose at least one device.");
      return;
    }
    setSaving(true);
    setFormError(null);
    try {
      const saved = await api.saveSpace({ ...editor.space, name, description: editor.space.description.trim() });
      const list = await api.listSpaces();
      setSpaces(list);
      setEditor(null);
      pushToast({ kind: "success", title: editor.isNew ? "Space created" : "Space saved", message: `“${saved.name}” is ready to launch.` });
    } catch (err) {
      setFormError(errorText(err));
    } finally {
      setSaving(false);
    }
  };

  const remove = async () => {
    if (!deleting) return;
    try {
      await api.deleteSpace(deleting.id);
      const list = await api.listSpaces();
      setSpaces(list);
      pushToast({ kind: "info", title: "Space deleted", message: `“${deleting.name}” was removed.` });
      setDeleting(null);
    } catch (err) {
      pushToast({ kind: "error", title: "Could not delete space", message: errorText(err) });
      setDeleting(null);
    }
  };

  const restore = async (space: Space) => {
    setRestoringId(space.id);
    try {
      const res = await api.restoreSpace(space.id);
      await refreshMirrors();
      setRestoreReport({ space: space.name, started: res.started.length, errors: res.errors });
      pushToast({
        kind: res.errors.length ? "warning" : "success",
        title: `${space.name}: ${pluralize(res.started.length, "window")} started`,
        message: res.errors.length ? `${res.errors.length} could not start — see the report on the page.` : "All requested mirror windows are running.",
      });
    } catch (err) {
      setRestoreReport({ space: space.name, started: 0, errors: [errorText(err)] });
      pushToast({ kind: "error", title: `“${space.name}” could not start`, message: errorText(err) });
    } finally {
      setRestoringId(null);
    }
  };

  const stopSpaceMirrors = async (space: Space) => {
    const active = mirrors.filter((m) => space.deviceIds.includes(m.deviceId));
    if (active.length === 0) return;
    setStoppingId(space.id);
    try {
      await Promise.all(active.map((m) => api.stopMirror(m.id)));
      await refreshMirrors();
      pushToast({ kind: "info", title: `Stopped ${pluralize(active.length, "window")} for ${space.name}` });
    } catch (err) {
      pushToast({ kind: "error", title: "Could not stop every window", message: errorText(err) });
      await refreshMirrors();
    } finally {
      setStoppingId(null);
    }
  };

  const totalTiles = spaces.reduce((n, s) => n + s.deviceIds.length, 0);
  const activeSpaceWindows = mirrors.filter((m) => m.deviceId).length;

  return (
    <PageBody>
      <PageHeader
        icon={LayoutGrid}
        title="Multi-Screen Studio"
        description="Save up to four devices as a space and bring their scrcpy windows back in a consistent arrangement. Each window still starts with its own permission checks and profile."
        actions={
          <>
            <Button variant="secondary" size="sm" loading={refreshing} onClick={() => void doRefresh()}>
              <RefreshCw />
              Refresh
            </Button>
            <Button variant="primary" size="sm" onClick={openNew}>
              <Plus />
              New space
            </Button>
          </>
        }
      />

      <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
        <Stat icon={LayoutGrid} label="Saved spaces" value={spaces.length} hint="Each restores up to four mirror windows" />
        <Stat icon={Smartphone} label="Placed devices" value={totalTiles} hint="Device slots across all spaces" />
        <Stat icon={MonitorPlay} label="Active mirrors" value={activeSpaceWindows} hint="Running scrcpy processes, from any origin" tone={activeSpaceWindows ? "success" : "default"} />
        <Stat icon={CircleCheck} label="Ready devices" value={devices.filter((d) => d.online && d.trust === "trusted" && d.kind.startsWith("android")).length} hint="Online, trusted Android devices" tone="primary" />
      </div>

      {restoreReport ? (
        <Alert
          tone={restoreReport.errors.length ? "warning" : "success"}
          icon={restoreReport.errors.length ? TriangleExclamationPoint : CircleCheck}
          title={`${restoreReport.space}: ${pluralize(restoreReport.started, "window")} started${restoreReport.errors.length ? `, ${restoreReport.errors.length} problem${restoreReport.errors.length === 1 ? "" : "s"}` : ""}`}
          action={
            <Button size="xs" variant="ghost" onClick={() => setRestoreReport(null)}>
              Dismiss
            </Button>
          }
        >
          {restoreReport.errors.length ? (
            <ul className="mt-1 list-disc space-y-1 pl-4">
              {restoreReport.errors.map((e) => (
                <li key={e}>{e}</li>
              ))}
            </ul>
          ) : (
            "Every device in the space started. Windows are positioned by MIRRORA and clamped to your primary display when needed."
          )}
        </Alert>
      ) : null}

      {sortedSpaces.length === 0 ? (
        <Card className="p-6">
          <EmptyState
            icon={LayoutGrid}
            title="No multi-screen spaces yet"
            description="Create a space for the devices you use together — for example your phone and tablet on a grid. Restoring it opens one supervised mirror window per ready device."
            action={
              <Button variant="primary" size="sm" onClick={openNew}>
                <Plus />
                Create your first space
              </Button>
            }
          />
        </Card>
      ) : (
        <div className="grid gap-4 lg:grid-cols-2">
          {sortedSpaces.map((space) => {
            const ws = spaces.find((s) => s.id === space.id) ?? space;
            const spaceDevices = ws.deviceIds.map((id) => devices.find((d) => d.id === id) ?? null);
            const running = mirrors.filter((m) => ws.deviceIds.includes(m.deviceId));
            const profile = ws.profileId ? profiles.find((p) => p.id === ws.profileId) : null;
            const busy = restoringId === ws.id;
            const readyCount = spaceDevices.filter((d) => d && d.online && d.trust === "trusted" && d.kind.startsWith("android")).length;

            return (
              <Card key={ws.id} className="flex flex-col gap-4 p-4 sm:p-5">
                <CardHeader
                  icon={layoutIcon(ws.layout)}
                  title={ws.name}
                  description={ws.description || "No description."}
                  action={
                    <Badge tone={running.length ? "success" : "neutral"}>
                      <StatusDot tone={running.length ? "success" : "neutral"} className="size-1.5" />
                      {running.length ? `${running.length} running` : "Idle"}
                    </Badge>
                  }
                />

                <div className="grid grid-cols-2 gap-2 text-xs sm:grid-cols-3">
                  <div className="rounded-lg border border-line bg-surface-2/50 px-3 py-2">
                    <p className="text-[10.5px] font-bold uppercase tracking-[0.1em] text-fg-subtle">Arrangement</p>
                    <p className="mt-0.5 font-semibold text-fg">{layoutLabel(ws.layout, ws.columns)}</p>
                  </div>
                  <div className="rounded-lg border border-line bg-surface-2/50 px-3 py-2">
                    <p className="text-[10.5px] font-bold uppercase tracking-[0.1em] text-fg-subtle">Profile</p>
                    <p className="mt-0.5 truncate font-semibold text-fg">{profile ? profile.name : "App default"}</p>
                  </div>
                  <div className="rounded-lg border border-line bg-surface-2/50 px-3 py-2">
                    <p className="text-[10.5px] font-bold uppercase tracking-[0.1em] text-fg-subtle">Updated</p>
                    <p className="mt-0.5 font-semibold text-fg">{formatDateTime(ws.updatedAt)}</p>
                  </div>
                </div>

                {/* Visual preview of where windows will land */}
                <div
                  className={
                    ws.layout === "horizontal"
                      ? "flex gap-2 overflow-x-auto pb-1"
                      : ws.layout === "vertical"
                        ? "flex flex-col gap-2"
                        : `grid gap-2 ${ws.columns >= 4 ? "grid-cols-2 sm:grid-cols-4" : ws.columns === 3 ? "grid-cols-3" : ws.columns === 2 ? "grid-cols-2" : "grid-cols-1"}`
                  }
                >
                  {spaceDevices.map((d, idx) => {
                    const live = d ? running.some((m) => m.deviceId === d.id) : false;
                    return (
                      <div
                        key={`${ws.id}-${ws.deviceIds[idx] ?? idx}`}
                        className="flex min-w-0 items-center gap-2 rounded-xl border border-line bg-bg-elev/70 p-2.5"
                        style={ws.layout === "horizontal" ? { minWidth: 190 } : undefined}
                      >
                        {d ? (
                          <DeviceAvatar kind={d.kind} online={d.online} size="sm" />
                        ) : (
                          <span className="grid size-8 shrink-0 place-items-center rounded-[10px] border border-dashed border-line-strong text-fg-subtle">
                            <TriangleExclamationPoint className="size-4" />
                          </span>
                        )}
                        <div className="min-w-0 flex-1">
                          <p className="truncate text-xs font-bold text-fg">{d ? d.alias || d.name : "Removed device"}</p>
                          <p className="truncate text-[11px] text-fg-subtle">
                            {d ? `${deviceKindLabel(d.kind)} · ${d.online ? (d.trust === "trusted" ? "ready" : d.trust) : "offline"}` : "Re-add or remove it from this space"}
                          </p>
                        </div>
                        {live ? <MonitorPlay className="size-4 shrink-0 text-success" /> : null}
                      </div>
                    );
                  })}
                </div>

                <div className="flex flex-wrap items-center gap-2">
                  <Button
                    variant="primary"
                    size="sm"
                    loading={busy}
                    disabled={readyCount === 0 || busy}
                    title={
                      readyCount === 0
                        ? "No device in this space is an online, trusted Android device right now"
                        : "Open the space's mirror windows"
                    }
                    onClick={() => void restore(ws)}
                  >
                    <Play />
                    Open space
                  </Button>
                  {running.length > 0 ? (
                    <Button variant="danger-soft" size="sm" loading={stoppingId === ws.id} onClick={() => void stopSpaceMirrors(ws)}>
                      <Square />
                      Stop its windows
                    </Button>
                  ) : null}
                  <Button variant="ghost" size="sm" onClick={() => openEdit(ws)}>
                    <Pencil />
                    Edit
                  </Button>
                  <Button
                    variant="ghost"
                    size="sm"
                    className="ml-auto text-fg-muted hover:text-danger"
                    onClick={() => setDeleting(ws)}
                  >
                    <Trash />
                    Delete
                  </Button>
                </div>
                {ws.id === space.id && spaceDevices.some((d) => d && !(d.online && d.trust === "trusted" && d.kind.startsWith("android"))) ? (
                  <HonestNote>
                    {readyCount} of {spaceDevices.length} devices are ready. Opening the space attempts each device separately and reports which
                    ones could not start — it never skips the permission or trust check.
                  </HonestNote>
                ) : null}
              </Card>
            );
          })}
        </div>
      )}

      <HonestNote>
        Multi-Screen Studio tiles independent scrcpy windows on this PC. It does not merge phones into one virtual display, and it cannot
        show non-Android or MIRRORA Link devices because screen streaming over Link is not implemented in this build.
      </HonestNote>

      {settings.lowResourceMode ? (
        <Alert tone="info" icon={TriangleExclamationPoint} title="Low-resource mode is on">
          Nothing changes here, but scrcpy still uses one process per device. Prefer smaller profile sizes if video feels heavy on this
          laptop.
        </Alert>
      ) : null}

      {/* --------------------------------------------------- editor dialog */}
      <Dialog
        open={!!editor}
        onClose={() => {
          if (!saving) setEditor(null);
        }}
        title={editor?.isNew ? "New multi-screen space" : "Edit space"}
        description="A space remembers which devices belong together, how their windows are arranged, and which mirror profile they share."
        icon={<LayoutGrid className="size-4" />}
        size="lg"
        dismissible={!saving}
        footer={
          <>
            <Button variant="ghost" disabled={saving} onClick={() => setEditor(null)}>
              Cancel
            </Button>
            <Button variant="primary" loading={saving} onClick={() => void save()}>
              {editor?.isNew ? "Create space" : "Save space"}
            </Button>
          </>
        }
      >
        {editor ? (
          <div className="flex flex-col gap-4">
            {formError ? (
              <Alert tone="danger" icon={TriangleExclamationPoint} title="Space was not saved">
                {formError}
              </Alert>
            ) : null}

            <div className="grid gap-3 sm:grid-cols-2">
              <Field label="Name" hint="1–60 characters.">
                <Input
                  data-autofocus
                  maxLength={60}
                  placeholder="e.g. Desk setup"
                  value={editor.space.name}
                  onChange={(e) => setEditor({ ...editor, space: { ...editor.space, name: e.target.value } })}
                />
              </Field>
              <Field label="Mirror profile" hint="Used for every window in the space unless a device has its own default.">
                <Select
                  value={editor.space.profileId ?? ""}
                  onChange={(e) =>
                    setEditor({ ...editor, space: { ...editor.space, profileId: e.target.value || null } })
                  }
                >
                  <option value="">Device default / app default</option>
                  {profiles.map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.name}
                      {p.builtIn ? " · built-in" : ""}
                    </option>
                  ))}
                </Select>
              </Field>
            </div>

            <Field label="Description" hint={`${editor.space.description.length}/240 characters.`}>
              <Textarea
                maxLength={240}
                rows={2}
                placeholder="What is this space for?"
                value={editor.space.description}
                onChange={(e) => setEditor({ ...editor, space: { ...editor.space, description: e.target.value } })}
              />
            </Field>

            <Field label="Arrangement">
              <Segmented
                value={editor.space.layout as Layout}
                onChange={(v) => setEditor({ ...editor, space: { ...editor.space, layout: v } })}
                options={LAYOUTS.map((l) => ({ value: l.value, label: l.label, icon: l.icon, title: l.description }))}
              />
            </Field>
            <p className="-mt-2 text-[11.5px] text-fg-subtle">
              {LAYOUTS.find((l) => l.value === editor.space.layout)?.description}
            </p>

            {editor.space.layout === "grid" ? (
              <Field label="Columns" hint="1–4 columns. Windows are laid out left-to-right, top-to-bottom.">
                <Segmented
                  value={String(editor.space.columns)}
                  onChange={(v) => setEditor({ ...editor, space: { ...editor.space, columns: Number(v) } })}
                  options={["1", "2", "3", "4"].map((n) => ({ value: n, label: `${n} col${n === "1" ? "" : "s"}` }))}
                />
              </Field>
            ) : null}

            <Field
              label={`Devices (${editor.space.deviceIds.length}/4 selected)`}
              hint="Choose up to four known devices. Selection order sets their position in the arrangement."
            >
              {devices.length === 0 ? (
                <div className="rounded-xl border border-dashed border-line-strong px-3 py-4 text-center text-xs text-fg-muted">
                  No devices known yet. Connect one in Connectivity or Devices first.
                </div>
              ) : (
                <div className="grid gap-2 sm:grid-cols-2">
                  {devices.map((d) => {
                    const selected = editor.space.deviceIds.includes(d.id);
                    const full = !selected && editor.space.deviceIds.length >= 4;
                    const order = editor.space.deviceIds.indexOf(d.id) + 1;
                    const ready = d.online && d.trust === "trusted" && d.kind.startsWith("android");
                    return (
                      <button
                        key={d.id}
                        type="button"
                        disabled={full}
                        aria-pressed={selected}
                        onClick={() => toggleDevice(d.id)}
                        className={`focus-ring flex items-center gap-2.5 rounded-xl border px-3 py-2.5 text-left transition-colors disabled:cursor-not-allowed disabled:opacity-45 ${
                          selected ? "border-primary/60 bg-primary-soft" : "border-line bg-surface-2/40 hover:border-line-strong"
                        }`}
                      >
                        <span
                          className={`grid size-5 shrink-0 place-items-center rounded-md border text-[10.5px] font-bold ${
                            selected ? "border-primary bg-primary text-primary-fg" : "border-line-strong text-transparent"
                          }`}
                        >
                          {order > 0 ? order : "·"}
                        </span>
                        <DeviceAvatar kind={d.kind} online={d.online} size="sm" />
                        <span className="min-w-0 flex-1">
                          <span className="block truncate text-xs font-bold text-fg">{d.alias || d.name}</span>
                          <span className="block truncate text-[11px] text-fg-subtle">
                            {deviceKindLabel(d.kind)} · {ready ? "ready to mirror" : "will fail until ready"}
                          </span>
                        </span>
                        {selected ? <CircleCheck className="size-4 shrink-0 text-primary-strong" /> : null}
                      </button>
                    );
                  })}
                </div>
              )}
            </Field>

            {editor.space.deviceIds.length > 0 ? (
              <div className="rounded-xl border border-line bg-surface-2/40 p-3">
                <p className="mb-2 text-[11px] font-bold uppercase tracking-[0.1em] text-fg-subtle">Preview</p>
                <div
                  className={
                    editor.space.layout === "horizontal"
                      ? "flex flex-wrap gap-2"
                      : editor.space.layout === "vertical"
                        ? "flex flex-col gap-2"
                        : `grid gap-2 ${editor.space.columns >= 4 ? "grid-cols-4" : editor.space.columns === 3 ? "grid-cols-3" : editor.space.columns === 2 ? "grid-cols-2" : "grid-cols-1"}`
                  }
                >
                  {editor.space.deviceIds.map((id, i) => {
                    const d: Device | undefined = devices.find((x) => x.id === id);
                    return (
                      <div key={id} className="flex min-w-0 items-center gap-1.5 rounded-lg border border-line bg-bg-elev px-2 py-1.5">
                        <span className="text-[10.5px] font-bold text-fg-subtle">{i + 1}</span>
                        <span className="truncate text-[11.5px] font-semibold text-fg">{d ? d.alias || d.name : id}</span>
                      </div>
                    );
                  })}
                </div>
              </div>
            ) : null}

            <HonestNote>
              Opening a space starts each ready device with a fixed 420×470 window, positioned in a grid anchored near the top-left of your
              primary display. Windows that would land off-screen are clamped by scrcpy and the desktop.
            </HonestNote>
          </div>
        ) : null}
      </Dialog>

      <ConfirmDialog
        open={!!deleting}
        onClose={() => setDeleting(null)}
        onConfirm={() => void remove()}
        title={`Delete “${deleting?.name ?? ""}”?`}
        description="The saved arrangement is removed. Mirror windows that are already open are not closed."
        confirmLabel="Delete space"
        tone="danger"
        icon={<Trash className="size-4" />}
      />
    </PageBody>
  );
}
