import * as React from "react";
import {
  ClipboardCopy,
  ClipboardList,
  Plus,
  RefreshCw,
  Send,
  ShieldAlert,
  Trash2,
} from "lucide-react";
import { api, errorText } from "@/lib/api";
import { useAppStore } from "@/store/app";
import { formatTime } from "@/lib/format";
import { copyText } from "@/lib/clipboard";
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
  Select,
  Textarea,
  ToggleRow,
} from "@/components/ui/primitives";

export default function ClipboardPage() {
  const clipboard = useAppStore((s) => s.clipboard);
  const setClipboard = useAppStore((s) => s.setClipboard);
  const settings = useAppStore((s) => s.settings);
  const updateSettings = useAppStore((s) => s.updateSettings);
  const link = useAppStore((s) => s.link);
  const pushToast = useAppStore((s) => s.pushToast);

  const [draft, setDraft] = React.useState("");
  const [targetSessionId, setTargetSessionId] = React.useState<string>("");
  const [busy, setBusy] = React.useState(false);
  const [confirmClear, setConfirmClear] = React.useState(false);

  React.useEffect(() => {
    if (!targetSessionId && link.sessions.length > 0) {
      setTargetSessionId(link.sessions[0].id);
    }
  }, [link.sessions, targetSessionId]);

  const refresh = async () => {
    try {
      const list = await api.listClipboardHistory();
      setClipboard(list);
    } catch (e) {
      pushToast({ kind: "error", title: "Could not refresh clipboard history", message: errorText(e) });
    }
  };

  const handleSaveLocal = async () => {
    const text = draft.trim();
    if (!text) return;
    setBusy(true);
    try {
      const entry = await api.saveLocalClipboard(text);
      setClipboard([entry, ...clipboard.filter((c) => c.id !== entry.id)]);
      await copyText(text);
      setDraft("");
      pushToast({ kind: "success", title: "Saved to clipboard history" });
    } catch (e) {
      pushToast({ kind: "error", title: "Could not save clipboard text", message: errorText(e) });
    } finally {
      setBusy(false);
    }
  };

  const handleSendToPeer = async () => {
    const text = draft.trim();
    if (!text || !targetSessionId) return;
    setBusy(true);
    try {
      const entry = await api.linkSendClipboard(targetSessionId, text);
      setClipboard([entry, ...clipboard.filter((c) => c.id !== entry.id)]);
      setDraft("");
      pushToast({ kind: "success", title: "Sent to paired device" });
    } catch (e) {
      pushToast({ kind: "error", title: "Send failed", message: errorText(e) });
    } finally {
      setBusy(false);
    }
  };

  const handleDelete = async (id: string) => {
    try {
      await api.deleteClipboardEntry(id);
      setClipboard(clipboard.filter((c) => c.id !== id));
    } catch (e) {
      pushToast({ kind: "error", title: "Could not delete entry", message: errorText(e) });
    }
  };

  const handleClear = async () => {
    try {
      await api.clearClipboardHistory();
      setClipboard([]);
      pushToast({ kind: "info", title: "Clipboard history cleared" });
    } catch (e) {
      pushToast({ kind: "error", title: "Could not clear history", message: errorText(e) });
    } finally {
      setConfirmClear(false);
    }
  };

  return (
    <PageBody>
      <PageHeader
        icon={ClipboardList}
        title="Universal Clipboard"
        description="Opt-in text clipboard sharing across paired MIRRORA Link peers with local history and explicit privacy controls."
        actions={
          <div className="flex items-center gap-2">
            <Button variant="secondary" size="sm" onClick={() => void refresh()}>
              <RefreshCw />
              Refresh
            </Button>
            <Button
              variant="secondary"
              size="sm"
              disabled={clipboard.length === 0}
              onClick={() => setConfirmClear(true)}
            >
              <Trash2 />
              Clear history
            </Button>
          </div>
        }
      />

      <Alert tone="warning" title="Explicit opt-in only">
        MIRRORA never silently scrapes passwords, authentication codes, or system clipboard contents. Sync only runs when enabled below and permitted per device.
      </Alert>

      <div className="grid gap-5 lg:grid-cols-[minmax(0,1fr)_340px]">
        <div className="flex flex-col gap-5">
          <Card className="p-4">
            <CardHeader
              title="Compose & share text"
              description="Save a snippet locally or push it over an active encrypted MIRRORA Link session."
            />
            <div className="mt-3 flex flex-col gap-3">
              <Textarea
                rows={4}
                value={draft}
                onChange={(e) => setDraft(e.target.value)}
                placeholder="Paste or type text to save locally or send to a paired device…"
              />
              <div className="flex flex-wrap items-end justify-between gap-3">
                <Field label="Target MIRRORA Link session" className="min-w-[220px] flex-1">
                  <Select
                    value={targetSessionId}
                    onChange={(e) => setTargetSessionId(e.target.value)}
                    disabled={link.sessions.length === 0}
                  >
                    {link.sessions.length === 0 ? (
                      <option value="">No active Link sessions</option>
                    ) : (
                      link.sessions.map((s) => (
                        <option key={s.id} value={s.id}>
                          {s.deviceName} ({s.direction})
                        </option>
                      ))
                    )}
                  </Select>
                </Field>
                <div className="flex items-center gap-2">
                  <Button variant="secondary" size="sm" loading={busy} disabled={!draft.trim()} onClick={() => void handleSaveLocal()}>
                    <Plus />
                    Save local
                  </Button>
                  <Button
                    variant="primary"
                    size="sm"
                    loading={busy}
                    disabled={!draft.trim() || !targetSessionId}
                    onClick={() => void handleSendToPeer()}
                  >
                    <Send />
                    Send to peer
                  </Button>
                </div>
              </div>
            </div>
          </Card>

          <Card className="overflow-hidden">
            <CardHeader
              title={`History (${clipboard.length})`}
              description="Stored locally in SQLite inside MIRRORA's app data directory."
            />
            {clipboard.length === 0 ? (
              <EmptyState
                icon={ClipboardCopy}
                title="No clipboard items yet"
                description="Items you save locally or receive from paired devices will appear here."
              />
            ) : (
              <div className="divide-y divide-line/60">
                {clipboard.map((entry) => (
                  <div key={entry.id} className="flex items-start justify-between gap-3 px-4 py-3">
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-2 text-[11px]">
                        <Badge tone={entry.direction === "received" ? "info" : entry.direction === "sent" ? "primary" : "muted"}>
                          {entry.direction}
                        </Badge>
                        {entry.deviceName ? <span className="font-semibold text-fg-muted">{entry.deviceName}</span> : null}
                        <span className="text-fg-subtle">{formatTime(entry.ts)}</span>
                        {entry.applied ? <Badge tone="success">applied</Badge> : null}
                      </div>
                      <p className="mt-1.5 whitespace-pre-wrap break-words font-mono text-xs text-fg">
                        {entry.text}
                      </p>
                    </div>
                    <div className="flex shrink-0 items-center gap-1">
                      <CopyButton text={entry.text} label="Copy" />
                      <Button variant="ghost" size="sm" onClick={() => void handleDelete(entry.id)} aria-label="Delete clipboard item">
                        <Trash2 className="text-danger" />
                      </Button>
                    </div>
                  </div>
                ))}
              </div>
            )}
          </Card>
        </div>

        <div className="flex flex-col gap-4">
          <Card className="p-4">
            <CardHeader title="Sync controls" description="Global opt-in settings." />
            <div className="mt-3 flex flex-col gap-3">
              <ToggleRow
                title="Enable clipboard sync"
                description="Allow paired peers with clipboard permission to exchange text."
                checked={settings.clipboardSyncEnabled}
                onCheckedChange={(checked) => void updateSettings({ clipboardSyncEnabled: checked })}
              />
              <ToggleRow
                title="Auto-apply received text"
                description="Write incoming text to the Windows clipboard automatically."
                checked={settings.clipboardAutoApply}
                disabled={!settings.clipboardSyncEnabled}
                onCheckedChange={(checked) => void updateSettings({ clipboardAutoApply: checked })}
              />
            </div>
          </Card>

          <Card className="p-4">
            <div className="flex items-start gap-2.5">
              <ShieldAlert className="mt-0.5 size-4 shrink-0 text-warning" />
              <div className="text-xs leading-relaxed text-fg-muted">
                <p className="font-bold text-fg">Image clipboard status</p>
                <p className="mt-1">
                  Text synchronization is supported over MIRRORA Link. Image clipboard sync is planned and not active in this build.
                </p>
              </div>
            </div>
          </Card>

          <HonestNote>
            Every device must also have the <strong className="text-fg">Clipboard</strong> permission granted in Devices before receiving or sending.
          </HonestNote>
        </div>
      </div>

      <ConfirmDialog
        open={confirmClear}
        onClose={() => setConfirmClear(false)}
        title="Clear all clipboard history?"
        description="This permanently removes every saved clipboard entry from the local SQLite database."
        confirmLabel="Clear history"
        tone="danger"
        onConfirm={() => void handleClear()}
      />
    </PageBody>
  );
}
