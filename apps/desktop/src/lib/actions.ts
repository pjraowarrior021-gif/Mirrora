import { api, errorText } from "./api";
import { useAppStore } from "@/store/app";

/** Engage the Emergency Privacy Lock and show a confirmation toast. */
export async function engagePrivacyLock(): Promise<void> {
  const store = useAppStore.getState();
  if (store.privacy.locked) return;
  try {
    const privacy = await api.privacyLock();
    useAppStore.setState((s) => ({
      privacy,
      paletteOpen: false,
      detailDeviceId: null,
      lockEpoch: s.lockEpoch + 1,
    }));
    store.pushToast({
      kind: "warning",
      title: "Privacy lock engaged",
      message: "Mirrors were stopped, transfers paused, the Link listener stopped and clipboard sync disabled.",
    });
    // Refresh the surfaces the lock changes, so the UI never shows stale "running" state.
    void api.listActiveMirrors().then((mirrors) => useAppStore.setState({ mirrors })).catch(() => undefined);
    void api.listTransfers().then((transfers) => useAppStore.setState({ transfers })).catch(() => undefined);
    void api.linkStatus().then((link) => useAppStore.setState({ link })).catch(() => undefined);
    void api.listDevices().then((devices) => useAppStore.setState({ devices })).catch(() => undefined);
    void api.healthSnapshot().catch(() => undefined);
  } catch (err) {
    store.pushToast({ kind: "error", title: "Privacy lock failed", message: errorText(err) });
  }
}

export async function refreshDevices(opts: { quiet?: boolean } = {}): Promise<void> {
  const store = useAppStore.getState();
  try {
    const devices = await api.refreshDevices();
    useAppStore.setState({ devices });
    if (!opts.quiet) {
      const online = devices.filter((d) => d.online).length;
      store.pushToast({
        kind: "info",
        title: "Devices refreshed",
        message: `${online} online of ${devices.length} known.`,
      });
    }
  } catch (err) {
    store.pushToast({ kind: "error", title: "Could not refresh devices", message: errorText(err) });
  }
}

export async function refreshMirrors(): Promise<void> {
  try {
    const mirrors = await api.listActiveMirrors();
    useAppStore.setState({ mirrors });
  } catch {
    // Non-fatal: the next event will reconcile.
  }
}

export async function refreshLink(): Promise<void> {
  try {
    const link = await api.linkStatus();
    useAppStore.getState().setLink(link);
  } catch {
    // Non-fatal.
  }
}

export async function refreshTransfers(): Promise<void> {
  try {
    const transfers = await api.listTransfers();
    useAppStore.setState({ transfers });
  } catch {
    // Non-fatal.
  }
}
