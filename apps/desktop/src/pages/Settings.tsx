import * as React from "react";
import { FolderOpen, Save, Settings as SettingsIcon, Wrench } from "lucide-react";
import { useAppStore } from "@/store/app";
import { pickDirectory } from "@/lib/dialogs";
import { PageBody, PageHeader } from "@/components/layout/PageHeader";
import { Button } from "@/components/ui/button";
import {
  Badge,
  Card,
  CardHeader,
  CopyButton,
  Field,
  HonestNote,
  Input,
  Segmented,
  Select,
  ToggleRow,
} from "@/components/ui/primitives";

export default function SettingsPage() {
  const settings = useAppStore((s) => s.settings);
  const updateSettings = useAppStore((s) => s.updateSettings);
  const profiles = useAppStore((s) => s.profiles);
  const tools = useAppStore((s) => s.tools);
  const dataDir = useAppStore((s) => s.dataDir);
  const downloadsDir = useAppStore((s) => s.downloadsDir);
  const recordingsDir = useAppStore((s) => s.recordingsDir);
  const version = useAppStore((s) => s.version);
  const platform = useAppStore((s) => s.platform);
  const pushToast = useAppStore((s) => s.pushToast);

  const [deviceName, setDeviceName] = React.useState(settings.deviceName);
  const [defaultRemotePath, setDefaultRemotePath] = React.useState(settings.filesDefaultRemotePath);
  const [auditRetention, setAuditRetention] = React.useState(String(settings.auditRetentionDays));
  const [saving, setSaving] = React.useState(false);

  React.useEffect(() => {
    setDeviceName(settings.deviceName);
    setDefaultRemotePath(settings.filesDefaultRemotePath);
    setAuditRetention(String(settings.auditRetentionDays));
  }, [settings.auditRetentionDays, settings.deviceName, settings.filesDefaultRemotePath]);

  const saveTextFields = async () => {
    setSaving(true);
    try {
      const days = Math.max(1, Math.min(365, Number(auditRetention) || 30));
      await updateSettings({
        deviceName: deviceName.trim() || "MIRRORA Desktop",
        filesDefaultRemotePath: defaultRemotePath.trim() || "/sdcard",
        auditRetentionDays: days,
      });
      pushToast({ kind: "success", title: "Settings saved" });
    } finally {
      setSaving(false);
    }
  };

  const chooseDownloadsDir = async () => {
    const dir = await pickDirectory("Choose default downloads folder");
    if (!dir) return;
    await updateSettings({ downloadsDir: dir });
    pushToast({ kind: "success", title: "Downloads folder updated" });
  };

  return (
    <PageBody>
      <PageHeader
        icon={SettingsIcon}
        title="Settings"
        description="Appearance, performance, connectivity defaults, storage paths, and detected external toolchain versions."
        actions={
          <Button variant="primary" size="sm" loading={saving} onClick={() => void saveTextFields()}>
            <Save />
            Save changes
          </Button>
        }
      />

      <div className="grid gap-5 lg:grid-cols-2">
        <Card className="p-4">
          <CardHeader title="General & appearance" description="Local preferences applied immediately." />
          <div className="mt-4 flex flex-col gap-4">
            <Field label="Desktop theme">
              <Segmented
                value={settings.theme}
                onChange={(v) => void updateSettings({ theme: v })}
                options={[
                  { value: "dark", label: "Dark graphite" },
                  { value: "light", label: "Light" },
                ]}
              />
            </Field>
            <Field label="This PC's display name" hint="Shown when pairing over MIRRORA Link.">
              <Input value={deviceName} onChange={(e) => setDeviceName(e.target.value)} />
            </Field>
            <ToggleRow
              title="Reduce motion"
              description="Minimize UI transitions and animations."
              checked={settings.reduceMotion}
              onCheckedChange={(checked) => void updateSettings({ reduceMotion: checked })}
            />
            <ToggleRow
              title="Low-resource mode"
              description="Prefer lighter defaults suited for older laptops."
              checked={settings.lowResourceMode}
              onCheckedChange={(checked) => void updateSettings({ lowResourceMode: checked })}
            />
            <ToggleRow
              title="Minimize to system tray"
              description="Keep MIRRORA running quietly in the tray when closing the window."
              checked={settings.minimizeToTray}
              onCheckedChange={(checked) => void updateSettings({ minimizeToTray: checked })}
            />
          </div>
        </Card>

        <Card className="p-4">
          <CardHeader title="Connectivity & safety" description="Control how devices connect and how destructive actions behave." />
          <div className="mt-4 flex flex-col gap-4">
            <Field label="Default mirror profile">
              <Select
                value={settings.defaultMirrorProfileId}
                onChange={(e) => void updateSettings({ defaultMirrorProfileId: e.target.value })}
              >
                {profiles.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name}
                  </option>
                ))}
              </Select>
            </Field>
            <ToggleRow
              title="Auto-reconnect trusted devices"
              description="Only applies to previously authorized and trusted devices."
              checked={settings.autoReconnect}
              onCheckedChange={(checked) => void updateSettings({ autoReconnect: checked })}
            />
            <ToggleRow
              title="Require connection approval"
              description="Prompt before accepting incoming MIRRORA Link connections."
              checked={settings.requireConnectionApproval}
              onCheckedChange={(checked) => void updateSettings({ requireConnectionApproval: checked })}
            />
            <ToggleRow
              title="Confirm destructive actions"
              description="Ask before deleting recordings, vault items, workflows, or audit logs."
              checked={settings.confirmDestructive}
              onCheckedChange={(checked) => void updateSettings({ confirmDestructive: checked })}
            />
          </div>
        </Card>

        <Card className="p-4">
          <CardHeader title="Storage & paths" description="All MIRRORA data stays on this machine." />
          <div className="mt-4 flex flex-col gap-3">
            <Field label="Default remote Android path">
              <Input value={defaultRemotePath} onChange={(e) => setDefaultRemotePath(e.target.value)} placeholder="/sdcard" />
            </Field>
            <Field label="Audit log retention (days)">
              <Input
                type="number"
                min={1}
                max={365}
                value={auditRetention}
                onChange={(e) => setAuditRetention(e.target.value)}
              />
            </Field>
            <div className="flex items-center justify-between gap-2 rounded-xl border border-line bg-surface-2 px-3 py-2 text-xs">
              <div className="min-w-0">
                <div className="font-bold text-fg">Downloads folder</div>
                <div className="truncate font-mono text-fg-muted">{settings.downloadsDir || downloadsDir || "Default"}</div>
              </div>
              <Button variant="secondary" size="sm" onClick={() => void chooseDownloadsDir()}>
                <FolderOpen />
                Change
              </Button>
            </div>
            <div className="flex items-center justify-between gap-2 rounded-xl border border-line bg-surface-2 px-3 py-2 text-xs">
              <div className="min-w-0">
                <div className="font-bold text-fg">App data directory</div>
                <div className="truncate font-mono text-fg-muted">{dataDir || "—"}</div>
              </div>
              {dataDir ? <CopyButton text={dataDir} label="Copy" /> : null}
            </div>
            <div className="flex items-center justify-between gap-2 rounded-xl border border-line bg-surface-2 px-3 py-2 text-xs">
              <div className="min-w-0">
                <div className="font-bold text-fg">Recordings directory</div>
                <div className="truncate font-mono text-fg-muted">{recordingsDir || "—"}</div>
              </div>
              {recordingsDir ? <CopyButton text={recordingsDir} label="Copy" /> : null}
            </div>
          </div>
        </Card>

        <Card className="p-4">
          <CardHeader
            title="Toolchain & runtime"
            description={`MIRRORA v${version || "0.1.0"} · ${platform || "Windows"}`}
            action={<Wrench className="size-4 text-fg-subtle" />}
          />
          <div className="mt-3 divide-y divide-line/60">
            {tools.map((tool) => (
              <div key={tool.name} className="flex items-start justify-between gap-3 py-2.5 text-xs">
                <div className="min-w-0">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="font-bold text-fg">{tool.name}</span>
                    <Badge tone={tool.available ? "success" : "warning"}>
                      {tool.available ? tool.version || "Available" : "Missing"}
                    </Badge>
                    <Badge tone="muted">{tool.license}</Badge>
                  </div>
                  <p className="mt-0.5 text-fg-muted">{tool.purpose}</p>
                  {tool.note ? <p className="mt-0.5 text-[11px] text-fg-subtle">{tool.note}</p> : null}
                </div>
              </div>
            ))}
          </div>
        </Card>
      </div>

      <HonestNote>
        Built as a local-first, open-source core desktop application. Respects scrcpy, ADB, and companion tool licenses.
      </HonestNote>
    </PageBody>
  );
}
