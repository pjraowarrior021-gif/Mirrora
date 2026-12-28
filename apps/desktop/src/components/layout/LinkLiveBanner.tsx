import * as React from "react";
import { Bell, BatteryCharging, BatteryMedium, Lock, Send, ShieldAlert, Square } from "lucide-react";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { api, isTauri, errorText } from "@/lib/api";
import { useAppStore } from "@/store/app";
import { Button } from "@/components/ui/button";

interface RemoteControlEvent {
  deviceId: string;
  deviceName: string;
  action: string;
}

interface DeviceStatusEvent {
  deviceId: string;
  deviceName: string;
  batteryPct: number | null;
  charging: boolean | null;
}

interface NotificationEvent {
  deviceName: string;
  appName: string;
  title: string;
  redacted: boolean;
}

export function LinkLiveBanner() {
  const link = useAppStore((s) => s.link);
  const pushToast = useAppStore((s) => s.pushToast);
  const [remote, setRemote] = React.useState<RemoteControlEvent | null>(null);
  const [phoneStatus, setPhoneStatus] = React.useState<DeviceStatusEvent | null>(null);
  const [notifCount, setNotifCount] = React.useState(0);
  const [lastNotif, setLastNotif] = React.useState<string | null>(null);

  React.useEffect(() => {
    if (!isTauri()) return;
    let active = true;
    const unsubs: Array<() => void> = [];

    const setup = async () => {
      unsubs.push(
        await listen<RemoteControlEvent>("remote-control-active", (ev) => {
          if (active) setRemote(ev.payload);
        }),
      );
      unsubs.push(
        await listen<DeviceStatusEvent>("device-status-updated", (ev) => {
          if (active) setPhoneStatus(ev.payload);
        }),
      );
      unsubs.push(
        await listen<NotificationEvent>("notification-received", (ev) => {
          if (!active) return;
          setNotifCount((c) => c + 1);
          setLastNotif(
            ev.payload.redacted
              ? `${ev.payload.appName} (hidden)`
              : `${ev.payload.appName}: ${ev.payload.title}`,
          );
        }),
      );
      unsubs.push(
        await listen("notifications-cleared", () => {
          if (active) {
            setNotifCount(0);
            setLastNotif(null);
          }
        }),
      );
    };

    void setup();
    return () => {
      active = false;
      for (const u of unsubs) u();
    };
  }, []);

  const primarySession = link.sessions[0] ?? null;
  if (!primarySession && !remote) return null;

  const stopControl = async () => {
    try {
      if (primarySession) {
        await api.linkCloseSession(primarySession.id);
      }
      setRemote(null);
      pushToast({ kind: "info", title: "Remote control stopped", message: "Closed the active Link session." });
    } catch (err) {
      pushToast({ kind: "error", title: "Could not stop session", message: errorText(err) });
    }
  };

  const ringPhone = async () => {
    if (!primarySession) return;
    try {
      await api.linkRingDevice(primarySession.id, "start");
      pushToast({ kind: "info", title: "Ringing phone", message: `Sent ring request to ${primarySession.deviceName}.` });
    } catch (err) {
      pushToast({ kind: "error", title: "Could not ring phone", message: errorText(err) });
    }
  };

  const sendFileViaLink = async () => {
    if (!primarySession) return;
    try {
      const selected = await open({ multiple: false, directory: false });
      if (!selected || typeof selected !== "string") return;
      await api.linkSendFile(primarySession.id, selected);
      pushToast({ kind: "success", title: "File sent over TLS 1.3", message: `Sent to ${primarySession.deviceName}.` });
    } catch (err) {
      pushToast({ kind: "error", title: "Link file send failed", message: errorText(err) });
    }
  };

  const panicLockAll = async () => {
    try {
      await api.linkPanicLockAll();
      setRemote(null);
    } catch (err) {
      pushToast({ kind: "error", title: "Panic lock failed", message: errorText(err) });
    }
  };

  return (
    <div className="flex flex-wrap items-center justify-between gap-2 border-b border-line bg-primary-soft/40 px-4 py-1.5 text-xs">
      <div className="flex min-w-0 flex-wrap items-center gap-3">
        {remote ? (
          <span className="inline-flex items-center gap-1.5 font-semibold text-warning">
            <ShieldAlert className="size-3.5" />
            Controlled by {remote.deviceName} ({remote.action})
          </span>
        ) : primarySession ? (
          <span className="font-medium text-fg">
            Link active: <strong>{primarySession.deviceName}</strong>
          </span>
        ) : null}

        {phoneStatus && phoneStatus.batteryPct !== null ? (
          <span className="inline-flex items-center gap-1 text-fg-muted">
            {phoneStatus.charging ? <BatteryCharging className="size-3.5 text-success" /> : <BatteryMedium className="size-3.5" />}
            {phoneStatus.batteryPct}%{phoneStatus.charging ? " charging" : ""}
          </span>
        ) : null}

        {notifCount > 0 ? (
          <span className="inline-flex min-w-0 items-center gap-1 truncate text-fg-muted">
            <Bell className="size-3.5 text-primary-strong" />
            {notifCount} notification{notifCount === 1 ? "" : "s"}
            {lastNotif ? ` · ${lastNotif}` : ""}
          </span>
        ) : null}
      </div>

      <div className="flex flex-wrap items-center gap-1.5">
        {primarySession ? (
          <>
            <Button variant="secondary" size="xs" onClick={() => void sendFileViaLink()}>
              <Send className="size-3" />
              Send file
            </Button>
            <Button variant="secondary" size="xs" onClick={() => void ringPhone()}>
              <Bell className="size-3" />
              Ring
            </Button>
          </>
        ) : null}
        {remote ? (
          <Button variant="danger-soft" size="xs" onClick={() => void stopControl()}>
            <Square className="size-3" />
            Stop control
          </Button>
        ) : null}
        <Button variant="danger-soft" size="xs" onClick={() => void panicLockAll()}>
          <Lock className="size-3" />
          Panic lock all
        </Button>
      </div>
    </div>
  );
}
