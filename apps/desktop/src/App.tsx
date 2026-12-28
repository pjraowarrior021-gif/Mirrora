import * as React from "react";
import { RefreshCw, TriangleExclamationPoint } from "lucide-react";
import { useAppStore } from "@/store/app";
import { pageMeta, SHORTCUT_PAGES, type PageId } from "@/lib/nav";
import { engagePrivacyLock } from "@/lib/actions";
import { Titlebar } from "@/components/layout/Titlebar";
import { LinkLiveBanner } from "@/components/layout/LinkLiveBanner";
import { Sidebar } from "@/components/layout/Sidebar";
import { Toaster } from "@/components/layout/Toaster";
import { PrivacyOverlay } from "@/components/layout/PrivacyOverlay";
import { CommandPalette } from "@/components/layout/CommandPalette";
import { DeviceDetail } from "@/components/DeviceDetail";
import { Logo } from "@/components/Logo";
import { Button } from "@/components/ui/button";
import { Spinner } from "@/components/ui/primitives";

// Every page is code-split so the first paint stays light on low-power laptops.
const OverviewPage = React.lazy(() => import("@/pages/Overview"));
const DevicesPage = React.lazy(() => import("@/pages/Devices"));
const ConnectivityPage = React.lazy(() => import("@/pages/Connectivity"));
const MirrorStudioPage = React.lazy(() => import("@/pages/MirrorStudio"));
const MultiScreenPage = React.lazy(() => import("@/pages/MultiScreen"));
const TvStudioPage = React.lazy(() => import("@/pages/TvStudio"));
const FileHubPage = React.lazy(() => import("@/pages/FileHub"));
const ClipboardPage = React.lazy(() => import("@/pages/Clipboard"));
const AudioStudioPage = React.lazy(() => import("@/pages/AudioStudio"));
const RecordingStudioPage = React.lazy(() => import("@/pages/RecordingStudio"));
const AutomationStudioPage = React.lazy(() => import("@/pages/AutomationStudio"));
const DeveloperConsolePage = React.lazy(() => import("@/pages/DeveloperConsole"));
const SecurityCenterPage = React.lazy(() => import("@/pages/SecurityCenter"));
const SettingsPage = React.lazy(() => import("@/pages/Settings"));

const PAGE_COMPONENTS: Record<PageId, React.LazyExoticComponent<React.ComponentType>> = {
  overview: OverviewPage,
  devices: DevicesPage,
  connectivity: ConnectivityPage,
  mirror: MirrorStudioPage,
  multi: MultiScreenPage,
  tv: TvStudioPage,
  files: FileHubPage,
  clipboard: ClipboardPage,
  audio: AudioStudioPage,
  recording: RecordingStudioPage,
  automation: AutomationStudioPage,
  developer: DeveloperConsolePage,
  security: SecurityCenterPage,
  settings: SettingsPage,
};

function isTypingTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  if (target.isContentEditable) return true;
  return Boolean(target.closest("input, textarea, select, [role='textbox'], [role='combobox']"));
}

class PageErrorBoundary extends React.Component<
  { children: React.ReactNode; pageLabel: string },
  { error: Error | null }
> {
  state: { error: Error | null } = { error: null };

  static getDerivedStateFromError(error: Error): { error: Error | null } {
    return { error };
  }

  componentDidCatch(error: Error): void {
    // Surface the failure in the dev console; the UI below tells the user what happened.
    console.error("MIRRORA page crashed:", error);
  }

  render(): React.ReactNode {
    if (!this.state.error) return this.props.children;
    return (
      <div className="panel mx-auto flex max-w-lg flex-col items-center gap-3 px-6 py-10 text-center">
        <span className="grid size-11 place-items-center rounded-2xl border border-danger/25 bg-danger-soft text-danger">
          <TriangleExclamationPoint className="size-5" />
        </span>
        <div>
          <h1 className="text-base font-extrabold text-fg">{this.props.pageLabel} hit an unexpected error</h1>
          <p className="mt-1 break-words text-xs leading-relaxed text-fg-muted">
            {this.state.error.message || "The page could not be rendered."}
          </p>
        </div>
        <div className="flex flex-wrap items-center justify-center gap-2">
          <Button variant="secondary" size="sm" onClick={() => this.setState({ error: null })}>
            Try again
          </Button>
          <Button variant="primary" size="sm" onClick={() => window.location.reload()}>
            <RefreshCw />
            Reload MIRRORA
          </Button>
        </div>
      </div>
    );
  }
}

function PageFallback() {
  return (
    <div className="flex flex-col items-center justify-center gap-3 py-24 text-fg-muted" role="status" aria-live="polite">
      <Spinner className="size-5 text-primary-strong" />
      <p className="text-xs font-semibold">Loading workspace…</p>
    </div>
  );
}

function BootScreen() {
  const booting = useAppStore((s) => s.booting);
  const bootError = useAppStore((s) => s.bootError);
  const bootstrap = useAppStore((s) => s.bootstrap);
  return (
    <div className="relative flex min-h-0 flex-1 items-center justify-center overflow-hidden bg-ambient p-6">
      <div className="glass relative w-full max-w-md rounded-panel border border-line p-7 text-center shadow-pop">
        <div className="mx-auto mb-4 grid size-14 place-items-center rounded-2xl border border-line bg-surface-2 shadow-soft">
          <Logo size={30} />
        </div>
        {bootError ? (
          <>
            <h1 className="text-lg font-extrabold tracking-[-0.02em] text-fg">MIRRORA could not start its local engine</h1>
            <p className="mt-2 break-words text-[13px] leading-relaxed text-fg-muted">{bootError}</p>
            <Button variant="primary" className="mt-5" loading={booting} onClick={() => void bootstrap()}>
              <RefreshCw />
              Try again
            </Button>
          </>
        ) : (
          <>
            <h1 className="text-lg font-extrabold tracking-[-0.02em] text-fg">Starting MIRRORA</h1>
            <p className="mt-2 text-[13px] leading-relaxed text-fg-muted">
              Opening the local vault, checking ADB and loading your devices. Nothing leaves this computer.
            </p>
            <div className="mt-5 flex items-center justify-center gap-2 text-xs font-semibold text-fg-muted" role="status" aria-live="polite">
              <Spinner className="size-4 text-primary-strong" />
              Connecting to the local engine…
            </div>
          </>
        )}
      </div>
    </div>
  );
}

export default function App() {
  const ready = useAppStore((s) => s.ready);
  const page = useAppStore((s) => s.page);
  const bootstrap = useAppStore((s) => s.bootstrap);
  const meta = pageMeta(page);
  const Page = PAGE_COMPONENTS[page];

  React.useEffect(() => {
    void bootstrap();
  }, [bootstrap]);

  React.useEffect(() => {
    document.title = `${meta.label} · MIRRORA`;
  }, [meta.label]);

  // Global shortcuts: palette, privacy lock and page jumping. Typing in a field never triggers them.
  React.useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const mod = e.ctrlKey || e.metaKey;
      const key = e.key.toLowerCase();
      if (mod && !e.shiftKey && !e.altKey && key === "k") {
        e.preventDefault();
        const st = useAppStore.getState();
        if (!st.privacy.locked) st.setPaletteOpen(!st.paletteOpen);
        return;
      }
      if (mod && e.shiftKey && !e.altKey && key === "l") {
        e.preventDefault();
        void engagePrivacyLock();
        return;
      }
      if (!mod || e.shiftKey || e.altKey) return;
      if (isTypingTarget(e.target)) return;
      if (/^[0-9]$/.test(key)) {
        const index = key === "0" ? 9 : Number(key) - 1;
        const target = SHORTCUT_PAGES[index];
        if (target) {
          e.preventDefault();
          useAppStore.getState().setPage(target);
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  if (!ready) {
    return (
      <div className="flex h-screen flex-col overflow-hidden bg-bg text-fg">
        <Titlebar />
        <BootScreen />
      </div>
    );
  }

  return (
    <div className="flex h-screen flex-col overflow-hidden bg-bg text-fg">
      <Titlebar />
      <LinkLiveBanner />
      <div className="flex min-h-0 flex-1">
        <Sidebar />
        <main
          key={page}
          id="main-scroll"
          aria-label={`${meta.label} workspace`}
          className="relative min-w-0 flex-1 overflow-y-auto bg-ambient"
        >
          <div className="mx-auto w-full max-w-[1480px] px-4 py-5 sm:px-6 lg:px-8 lg:py-7">
            <PageErrorBoundary key={page} pageLabel={meta.label}>
              <React.Suspense fallback={<PageFallback />}>
                <Page />
              </React.Suspense>
            </PageErrorBoundary>
          </div>
        </main>
      </div>

      <CommandPalette />
      <DeviceDetail />
      <PrivacyOverlay />
      <Toaster />
    </div>
  );
}
