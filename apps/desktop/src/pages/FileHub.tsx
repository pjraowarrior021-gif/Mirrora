import * as React from "react";
import {
  ArrowDownToLine,
  ArrowUpFromLine,
  CheckCircle2,
  Folder,
  FolderOpen,
  HardDrive,
  Lock,
  Pause,
  Play,
  RefreshCw,
  ShieldCheck,
  Trash2,
  Upload,
  X,
} from "lucide-react";
import { api, errorText } from "@/lib/api";
import { useAppStore } from "@/store/app";
import { pickDirectory, pickFile } from "@/lib/dialogs";
import { basename, formatBytes, formatEpochSeconds, formatSpeed, percent, shortFingerprint } from "@/lib/format";
import type { ConflictPolicy, RemoteEntry, TransferRecord, VaultEntry } from "@/lib/types";
import { PageBody, PageHeader } from "@/components/layout/PageHeader";
import { DeviceSelect } from "@/components/DeviceSelect";
import { Button } from "@/components/ui/button";
import { ConfirmDialog } from "@/components/ui/dialog";
import {
  Alert,
  Badge,
  Card,
  CardHeader,
  EmptyState,
  Field,
  HonestNote,
  Input,
  Progress,
  Select,
  Tabs,
} from "@/components/ui/primitives";

type TabId = "browse" | "transfers" | "vault";

function parentPath(path: string): string {
  const clean = path.replace(/\/+$/, "");
  if (!clean || clean === "/") return "/";
  const idx = clean.lastIndexOf("/");
  if (idx <= 0) return "/";
  return clean.slice(0, idx);
}

function joinRemote(base: string, name: string): string {
  const cleanBase = base.replace(/\/+$/, "") || "";
  return `${cleanBase}/${name}`;
}

function joinLocal(dir: string, name: string): string {
  const sep = dir.includes("\\") ? "\\" : "/";
  const clean = dir.replace(/[\\/]+$/, "");
  return `${clean}${sep}${name}`;
}

function transferTone(status: string): "success" | "info" | "warning" | "danger" | "muted" {
  switch (status) {
    case "completed":
      return "success";
    case "active":
    case "queued":
      return "info";
    case "paused":
    case "duplicate":
      return "warning";
    case "failed":
      return "danger";
    default:
      return "muted";
  }
}

export default function FileHubPage() {
  const devices = useAppStore((s) => s.devices);
  const transfers = useAppStore((s) => s.transfers);
  const setTransfers = useAppStore((s) => s.setTransfers);
  const vault = useAppStore((s) => s.vault);
  const setVault = useAppStore((s) => s.setVault);
  const settings = useAppStore((s) => s.settings);
  const downloadsDir = useAppStore((s) => s.downloadsDir);
  const pushToast = useAppStore((s) => s.pushToast);

  const [tab, setTab] = React.useState<TabId>("browse");
  const [deviceId, setDeviceId] = React.useState<string>(() => {
    const online = devices.find((d) => d.online && d.serial);
    return online?.id ?? devices[0]?.id ?? "";
  });
  const [remotePath, setRemotePath] = React.useState<string>(settings.filesDefaultRemotePath || "/sdcard");
  const [pathInput, setPathInput] = React.useState<string>(settings.filesDefaultRemotePath || "/sdcard");
  const [entries, setEntries] = React.useState<RemoteEntry[]>([]);
  const [loadingDir, setLoadingDir] = React.useState(false);
  const [dirError, setDirError] = React.useState<string | null>(null);
  const [conflictPolicy, setConflictPolicy] = React.useState<ConflictPolicy>("ask");
  const [busyId, setBusyId] = React.useState<string | null>(null);
  const [deleteVaultItem, setDeleteVaultItem] = React.useState<VaultEntry | null>(null);
  const [extractOverwrite, setExtractOverwrite] = React.useState(false);

  const selectedDevice = devices.find((d) => d.id === deviceId) ?? null;
  const activeCount = transfers.filter((t) => t.status === "active" || t.status === "queued").length;

  React.useEffect(() => {
    if (!deviceId && devices.length > 0) {
      const next = devices.find((d) => d.online && d.serial) ?? devices[0];
      if (next) setDeviceId(next.id);
    }
  }, [deviceId, devices]);

  const loadDir = React.useCallback(
    async (targetDevice: string, path: string) => {
      if (!targetDevice) return;
      setLoadingDir(true);
      setDirError(null);
      try {
        const listing = await api.listRemoteDir(targetDevice, path);
        setRemotePath(listing.path);
        setPathInput(listing.path);
        setEntries(listing.entries);
      } catch (e) {
        setDirError(errorText(e));
        setEntries([]);
      } finally {
        setLoadingDir(false);
      }
    },
    [],
  );

  React.useEffect(() => {
    if (tab === "browse" && selectedDevice?.online && selectedDevice.serial) {
      void loadDir(selectedDevice.id, remotePath);
    }
  }, [tab, selectedDevice?.id, selectedDevice?.online, selectedDevice?.serial]);

  const refreshTransfers = React.useCallback(async () => {
    try {
      const list = await api.listTransfers();
      setTransfers(list);
    } catch (e) {
      pushToast({ kind: "error", title: "Could not refresh transfers", message: errorText(e) });
    }
  }, [pushToast, setTransfers]);

  const refreshVault = React.useCallback(async () => {
    try {
      const list = await api.vaultList();
      setVault(list);
    } catch (e) {
      pushToast({ kind: "error", title: "Could not refresh vault", message: errorText(e) });
    }
  }, [pushToast, setVault]);

  const handleUpload = async () => {
    if (!selectedDevice) return;
    const localPath = await pickFile("Select file to upload to device");
    if (!localPath) return;
    const targetRemote = joinRemote(remotePath, basename(localPath));
    setBusyId("upload");
    try {
      const rec = await api.enqueueTransfer({
        deviceId: selectedDevice.id,
        direction: "upload",
        localPath,
        remotePath: targetRemote,
        conflictPolicy,
      });
      setTransfers([rec, ...transfers.filter((t) => t.id !== rec.id)]);
      pushToast({ kind: "success", title: "Upload queued", message: basename(localPath) });
      setTab("transfers");
    } catch (e) {
      pushToast({ kind: "error", title: "Upload failed", message: errorText(e) });
    } finally {
      setBusyId(null);
    }
  };

  const handleDownload = async (entry: RemoteEntry) => {
    if (!selectedDevice) return;
    const dir = (await pickDirectory("Choose destination folder")) || downloadsDir;
    if (!dir) return;
    const targetLocal = joinLocal(dir, entry.name);
    const sourceRemote = joinRemote(remotePath, entry.name);
    setBusyId(entry.name);
    try {
      const rec = await api.enqueueTransfer({
        deviceId: selectedDevice.id,
        direction: "download",
        localPath: targetLocal,
        remotePath: sourceRemote,
        conflictPolicy,
      });
      setTransfers([rec, ...transfers.filter((t) => t.id !== rec.id)]);
      pushToast({ kind: "success", title: "Download queued", message: entry.name });
    } catch (e) {
      pushToast({ kind: "error", title: "Download failed", message: errorText(e) });
    } finally {
      setBusyId(null);
    }
  };

  const transferAction = async (rec: TransferRecord, action: "pause" | "resume" | "cancel") => {
    setBusyId(rec.id);
    try {
      const updated =
        action === "pause"
          ? await api.pauseTransfer(rec.id)
          : action === "resume"
            ? await api.resumeTransfer(rec.id)
            : await api.cancelTransfer(rec.id);
      setTransfers(transfers.map((t) => (t.id === updated.id ? updated : t)));
    } catch (e) {
      pushToast({ kind: "error", title: `Could not ${action} transfer`, message: errorText(e) });
    } finally {
      setBusyId(null);
    }
  };

  const handleVaultStore = async () => {
    const localPath = await pickFile("Encrypt and store file in MIRRORA Vault");
    if (!localPath) return;
    setBusyId("vault-store");
    try {
      const entry = await api.vaultStore(localPath);
      setVault([entry, ...vault.filter((v) => v.id !== entry.id)]);
      pushToast({ kind: "success", title: "Stored in Vault", message: `${entry.originalName} encrypted with SHA-256 verification.` });
    } catch (e) {
      pushToast({ kind: "error", title: "Vault encryption failed", message: errorText(e) });
    } finally {
      setBusyId(null);
    }
  };

  const handleVaultExtract = async (entry: VaultEntry) => {
    const dir = await pickDirectory(`Extract ${entry.originalName} to folder`);
    if (!dir) return;
    setBusyId(entry.id);
    try {
      const outPath = await api.vaultExtract(entry.id, dir, extractOverwrite);
      pushToast({ kind: "success", title: "Extracted from Vault", message: outPath });
    } catch (e) {
      pushToast({ kind: "error", title: "Vault extraction failed", message: errorText(e) });
    } finally {
      setBusyId(null);
    }
  };

  const handleVaultDelete = async () => {
    if (!deleteVaultItem) return;
    try {
      await api.vaultDelete(deleteVaultItem.id);
      setVault(vault.filter((v) => v.id !== deleteVaultItem.id));
      pushToast({ kind: "info", title: "Vault item deleted", message: deleteVaultItem.originalName });
    } catch (e) {
      pushToast({ kind: "error", title: "Could not delete vault item", message: errorText(e) });
    } finally {
      setDeleteVaultItem(null);
    }
  };

  const sortedEntries = React.useMemo(() => {
    return [...entries].sort((a, b) => {
      if (a.isDir !== b.isDir) return a.isDir ? -1 : 1;
      return a.name.localeCompare(b.name);
    });
  }, [entries]);

  return (
    <PageBody>
      <PageHeader
        icon={FolderOpen}
        title="File Hub"
        description="Two-way ADB file browsing, SHA-256 verified transfer queue with pause/resume, and encrypted local Vault storage."
        actions={
          <Button variant="secondary" size="sm" onClick={() => (tab === "vault" ? void refreshVault() : void refreshTransfers())}>
            <RefreshCw />
            Refresh
          </Button>
        }
      />

      <Tabs
        value={tab}
        onChange={(v) => setTab(v as TabId)}
        items={[
          { id: "browse", label: "Device browser" },
          { id: "transfers", label: "Transfer queue", count: activeCount || undefined },
          { id: "vault", label: "Encrypted Vault", count: vault.length || undefined },
        ]}
      />

      {tab === "browse" ? (
        <div className="flex flex-col gap-4">
          <Card className="p-4">
            <div className="grid gap-3 md:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_180px_auto] md:items-end">
              <Field label="Device">
                <DeviceSelect devices={devices} value={deviceId} onChange={setDeviceId} />
              </Field>
              <Field label="Remote path">
                <form
                  className="flex gap-2"
                  onSubmit={(e) => {
                    e.preventDefault();
                    if (selectedDevice) void loadDir(selectedDevice.id, pathInput);
                  }}
                >
                  <Input
                    value={pathInput}
                    onChange={(e) => setPathInput(e.target.value)}
                    placeholder="/sdcard"
                    aria-label="Remote directory path"
                  />
                  <Button type="submit" variant="secondary" size="sm" disabled={!selectedDevice?.online || loadingDir}>
                    Go
                  </Button>
                </form>
              </Field>
              <Field label="If file exists">
                <Select value={conflictPolicy} onChange={(e) => setConflictPolicy(e.target.value as ConflictPolicy)}>
                  <option value="ask">Ask / fail safely</option>
                  <option value="keep_both">Keep both</option>
                  <option value="overwrite">Overwrite</option>
                </Select>
              </Field>
              <Button
                variant="primary"
                size="sm"
                loading={busyId === "upload"}
                disabled={!selectedDevice?.online || !selectedDevice?.serial}
                onClick={() => void handleUpload()}
              >
                <Upload />
                Upload file
              </Button>
            </div>
          </Card>

          {dirError ? <Alert tone="danger" title="Could not list directory">{dirError}</Alert> : null}

          <Card className="overflow-hidden">
            <CardHeader
              title={remotePath || "/sdcard"}
              description={
                selectedDevice
                  ? `${selectedDevice.alias || selectedDevice.name} · downloads default to ${downloadsDir || "system downloads"}`
                  : "Select an online ADB device to browse its storage."
              }
              action={
                <div className="flex items-center gap-2">
                  <Button
                    variant="secondary"
                    size="sm"
                    disabled={!selectedDevice?.online || remotePath === "/"}
                    onClick={() => selectedDevice && void loadDir(selectedDevice.id, parentPath(remotePath))}
                  >
                    Up
                  </Button>
                  <Button
                    variant="secondary"
                    size="sm"
                    loading={loadingDir}
                    disabled={!selectedDevice?.online}
                    onClick={() => selectedDevice && void loadDir(selectedDevice.id, remotePath)}
                  >
                    <RefreshCw />
                    Reload
                  </Button>
                </div>
              }
            />

            {!selectedDevice?.online || !selectedDevice?.serial ? (
              <EmptyState
                icon={HardDrive}
                title="No online ADB device selected"
                description="Connect an Android device over USB or Wi-Fi ADB with file access granted to browse remote folders and queue transfers."
              />
            ) : sortedEntries.length === 0 ? (
              <EmptyState
                icon={Folder}
                title={loadingDir ? "Reading directory…" : "Empty folder"}
                description={loadingDir ? "Fetching entries over ADB." : "No files or folders were returned for this path."}
              />
            ) : (
              <div className="overflow-x-auto">
                <table className="w-full min-w-[600px] border-collapse text-left text-xs">
                  <thead>
                    <tr className="border-b border-line bg-surface-2/60 text-[11px] font-bold uppercase tracking-[0.08em] text-fg-subtle">
                      <th className="px-4 py-2.5">Name</th>
                      <th className="px-4 py-2.5">Size</th>
                      <th className="px-4 py-2.5">Modified</th>
                      <th className="px-4 py-2.5 text-right">Action</th>
                    </tr>
                  </thead>
                  <tbody>
                    {sortedEntries.map((entry) => (
                      <tr key={entry.name} className="border-b border-line/60 last:border-b-0 hover:bg-surface-2/40">
                        <td className="px-4 py-2.5">
                          <button
                            type="button"
                            className="flex items-center gap-2 font-semibold text-fg hover:text-primary-strong"
                            onClick={() => {
                              if (entry.isDir) {
                                void loadDir(selectedDevice.id, joinRemote(remotePath, entry.name));
                              }
                            }}
                          >
                            {entry.isDir ? (
                              <Folder className="size-4 text-primary-strong" />
                            ) : (
                              <ArrowDownToLine className="size-4 text-fg-muted" />
                            )}
                            <span className="truncate">{entry.name}</span>
                            {entry.isSymlink ? <Badge tone="muted">symlink</Badge> : null}
                          </button>
                        </td>
                        <td className="px-4 py-2.5 text-fg-muted">{entry.isDir ? "—" : formatBytes(entry.size)}</td>
                        <td className="px-4 py-2.5 text-fg-muted">{formatEpochSeconds(entry.modifiedEpochS)}</td>
                        <td className="px-4 py-2.5 text-right">
                          {entry.isDir ? (
                            <Button
                              variant="ghost"
                              size="sm"
                              onClick={() => void loadDir(selectedDevice.id, joinRemote(remotePath, entry.name))}
                            >
                              Open
                            </Button>
                          ) : (
                            <Button
                              variant="secondary"
                              size="sm"
                              loading={busyId === entry.name}
                              onClick={() => void handleDownload(entry)}
                            >
                              <ArrowDownToLine />
                              Download
                            </Button>
                          )}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Card>

          <HonestNote>
            Existing files are never silently overwritten when the conflict policy is set to Ask. All completed transfers compute SHA-256 digests where supported.
          </HonestNote>
        </div>
      ) : null}

      {tab === "transfers" ? (
        <Card className="overflow-hidden">
          <CardHeader
            title="Transfer queue"
            description="Pause, resume or cancel uploads and downloads. Digests are checked after transfer completes."
          />
          {transfers.length === 0 ? (
            <EmptyState
              icon={ArrowUpFromLine}
              title="No transfers yet"
              description="Queue an upload or download from the Device browser tab to track progress and hash verification here."
            />
          ) : (
            <div className="divide-y divide-line/60">
              {transfers.map((rec) => {
                const pct = percent(rec.transferredBytes, rec.totalBytes);
                return (
                  <div key={rec.id} className="flex flex-col gap-2.5 px-4 py-3.5 sm:flex-row sm:items-center sm:justify-between">
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-2">
                        {rec.direction === "upload" ? (
                          <ArrowUpFromLine className="size-4 text-primary-strong" />
                        ) : (
                          <ArrowDownToLine className="size-4 text-info" />
                        )}
                        <span className="truncate text-sm font-bold text-fg">{basename(rec.direction === "upload" ? rec.localPath : rec.remotePath)}</span>
                        <Badge tone={transferTone(rec.status)}>{rec.status}</Badge>
                        {rec.verified ? (
                          <Badge tone="success">
                            <CheckCircle2 className="size-3" />
                            SHA-256 verified
                          </Badge>
                        ) : null}
                      </div>
                      <p className="mt-1 truncate text-xs text-fg-muted">
                        {rec.deviceName} · {rec.direction === "upload" ? `${rec.localPath} → ${rec.remotePath}` : `${rec.remotePath} → ${rec.localPath}`}
                      </p>
                      <div className="mt-2 flex items-center gap-3">
                        <Progress value={pct} className="h-1.5 flex-1" />
                        <span className="shrink-0 text-[11px] font-semibold text-fg-subtle">
                          {formatBytes(rec.transferredBytes)} / {formatBytes(rec.totalBytes)} ({pct}%)
                          {rec.speedBps ? ` · ${formatSpeed(rec.speedBps)}` : ""}
                        </span>
                      </div>
                      {rec.error ? <p className="mt-1 text-xs font-semibold text-danger">{rec.error}</p> : null}
                    </div>
                    <div className="flex shrink-0 items-center gap-1.5">
                      {rec.status === "active" || rec.status === "queued" ? (
                        <Button
                          variant="secondary"
                          size="sm"
                          loading={busyId === rec.id}
                          onClick={() => void transferAction(rec, "pause")}
                        >
                          <Pause />
                          Pause
                        </Button>
                      ) : null}
                      {rec.status === "paused" ? (
                        <Button
                          variant="secondary"
                          size="sm"
                          loading={busyId === rec.id}
                          onClick={() => void transferAction(rec, "resume")}
                        >
                          <Play />
                          Resume
                        </Button>
                      ) : null}
                      {rec.status === "active" || rec.status === "queued" || rec.status === "paused" ? (
                        <Button
                          variant="ghost"
                          size="sm"
                          loading={busyId === rec.id}
                          onClick={() => void transferAction(rec, "cancel")}
                        >
                          <X />
                          Cancel
                        </Button>
                      ) : null}
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </Card>
      ) : null}

      {tab === "vault" ? (
        <div className="flex flex-col gap-4">
          <Card className="p-4">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="flex items-center gap-2.5">
                <span className="grid size-9 place-items-center rounded-xl border border-line bg-surface-2 text-primary-strong">
                  <ShieldCheck className="size-4" />
                </span>
                <div>
                  <h2 className="text-sm font-bold text-fg">MIRRORA Encrypted Vault</h2>
                  <p className="text-xs text-fg-muted">
                    Store sensitive local files encrypted at rest with chunked authentication and SHA-256 verification.
                  </p>
                </div>
              </div>
              <div className="flex items-center gap-2">
                <label className="flex items-center gap-1.5 text-xs text-fg-muted">
                  <input
                    type="checkbox"
                    checked={extractOverwrite}
                    onChange={(e) => setExtractOverwrite(e.target.checked)}
                    className="accent-primary"
                  />
                  Allow overwrite on extract
                </label>
                <Button variant="primary" size="sm" loading={busyId === "vault-store"} onClick={() => void handleVaultStore()}>
                  <Lock />
                  Encrypt file
                </Button>
              </div>
            </div>
          </Card>

          <Card className="overflow-hidden">
            {vault.length === 0 ? (
              <EmptyState
                icon={Lock}
                title="Vault is empty"
                description="Encrypt any local file to keep an authenticated, integrity-checked copy inside MIRRORA's data directory."
              />
            ) : (
              <div className="divide-y divide-line/60">
                {vault.map((entry) => (
                  <div key={entry.id} className="flex flex-wrap items-center justify-between gap-3 px-4 py-3">
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="truncate text-sm font-bold text-fg">{entry.originalName}</span>
                        <Badge tone="primary">{entry.chunkCount} chunks</Badge>
                      </div>
                      <p className="mt-0.5 text-xs text-fg-muted">
                        Plaintext {formatBytes(entry.plaintextBytes)} · Stored {formatBytes(entry.storedBytes)} · SHA-256{" "}
                        <span className="font-mono">{shortFingerprint(entry.sha256)}</span>
                      </p>
                    </div>
                    <div className="flex items-center gap-1.5">
                      <Button
                        variant="secondary"
                        size="sm"
                        loading={busyId === entry.id}
                        onClick={() => void handleVaultExtract(entry)}
                      >
                        <ArrowDownToLine />
                        Extract
                      </Button>
                      <Button variant="ghost" size="sm" onClick={() => setDeleteVaultItem(entry)}>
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

      <ConfirmDialog
        open={Boolean(deleteVaultItem)}
        onClose={() => setDeleteVaultItem(null)}
        title="Delete encrypted Vault item?"
        description={
          deleteVaultItem
            ? `Permanently delete ${deleteVaultItem.originalName} from the local encrypted Vault. Your original source file is not modified.`
            : ""
        }
        confirmLabel="Delete item"
        tone="danger"
        onConfirm={() => void handleVaultDelete()}
      />
    </PageBody>
  );
}
