import * as React from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Copy, Minus, Moon, Search, Siren, Square, Sun, X } from "lucide-react";
import { isTauri } from "@/lib/api";
import { useAppStore } from "@/store/app";
import { pageMeta } from "@/lib/nav";
import { Logo } from "@/components/Logo";
import { Kbd } from "@/components/ui/primitives";
import { engagePrivacyLock } from "@/lib/actions";
import { cn } from "@/lib/cn";

export function Titlebar() {
  const page = useAppStore((s) => s.page);
  const theme = useAppStore((s) => s.settings.theme);
  const updateSettings = useAppStore((s) => s.updateSettings);
  const setPaletteOpen = useAppStore((s) => s.setPaletteOpen);
  const privacy = useAppStore((s) => s.privacy);
  const lockNow = React.useCallback(() => {
    void engagePrivacyLock();
  }, []);
  const meta = pageMeta(page);
  const [maximized, setMaximized] = React.useState(false);
  const tauri = isTauri();

  React.useEffect(() => {
    if (!tauri) return;
    const win = getCurrentWindow();
    let disposed = false;
    let unlisten: (() => void) | null = null;
    const sync = () => {
      win
        .isMaximized()
        .then((m) => {
          if (!disposed) setMaximized(m);
        })
        .catch(() => undefined);
    };
    sync();
    win
      .onResized(sync)
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => undefined);
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [tauri]);

  const win = () => getCurrentWindow();

  return (
    <header
      data-tauri-drag-region
      className="relative z-40 flex h-10 shrink-0 items-center justify-between gap-3 border-b border-line bg-bg-elev/95 pl-3 select-none"
      onDoubleClick={(e) => {
        if (!tauri) return;
        const target = e.target as HTMLElement;
        if (target.closest("button, input, a")) return;
        win()
          .toggleMaximize()
          .catch(() => undefined);
      }}
    >
      <div className="flex min-w-0 items-center gap-3" data-tauri-drag-region>
        <span className="flex items-center gap-2" data-tauri-drag-region>
          <Logo size={19} />
          <span className="text-[12px] font-extrabold tracking-[0.2em] text-fg">MIRRORA</span>
        </span>
        <span className="h-4 w-px bg-line-strong" aria-hidden="true" />
        <span className="truncate text-xs font-medium text-fg-muted" data-tauri-drag-region>
          {meta.label}
        </span>
      </div>

      <div className="flex h-full items-center gap-1">
        <button
          type="button"
          onClick={() => setPaletteOpen(true)}
          className="focus-ring mr-1.5 hidden h-7 items-center gap-2 rounded-lg border border-line bg-surface-2/70 px-2.5 text-xs text-fg-muted transition-colors hover:border-line-strong hover:text-fg md:inline-flex"
          aria-label="Open command palette"
        >
          <Search className="size-3.5" />
          <span className="pr-6">Jump to or run a command</span>
          <span className="flex items-center gap-0.5">
            <Kbd>Ctrl</Kbd>
            <Kbd>K</Kbd>
          </span>
        </button>

        <button
          type="button"
          title="Toggle light / dark theme"
          aria-label="Toggle light or dark theme"
          onClick={() => updateSettings({ theme: theme === "dark" ? "light" : "dark" })}
          className="focus-ring grid size-8 place-items-center rounded-lg text-fg-muted transition-colors hover:bg-surface-2 hover:text-fg"
        >
          {theme === "dark" ? <Sun className="size-4" /> : <Moon className="size-4" />}
        </button>

        <button
          type="button"
          title={privacy.locked ? "MIRRORA is locked" : "Engage Emergency Privacy Lock (Ctrl+Shift+L)"}
          aria-label="Engage Emergency Privacy Lock"
          disabled={privacy.locked}
          onClick={lockNow}
          className="focus-ring mr-1 inline-flex h-7 items-center gap-1.5 rounded-lg border border-danger/25 bg-danger-soft px-2 text-[11.5px] font-bold text-danger transition-colors hover:bg-danger/20 disabled:opacity-40"
        >
          <Siren className="size-3.5" />
          <span className="hidden sm:inline">Privacy Lock</span>
        </button>

        {tauri ? (
          <div className="ml-0.5 flex h-full items-stretch border-l border-line">
            <WindowButton label="Minimize" onClick={() => win().minimize().catch(() => undefined)}>
              <Minus className="size-3.5" />
            </WindowButton>
            <WindowButton
              label={maximized ? "Restore" : "Maximize"}
              onClick={() => win().toggleMaximize().catch(() => undefined)}
            >
              {maximized ? <Copy className="size-3" /> : <Square className="size-3" />}
            </WindowButton>
            <WindowButton
              label="Close"
              danger
              onClick={() => win().close().catch(() => undefined)}
            >
              <X className="size-4" />
            </WindowButton>
          </div>
        ) : null}
      </div>
    </header>
  );
}

function WindowButton({
  label,
  onClick,
  danger,
  children,
}: {
  label: string;
  onClick: () => void;
  danger?: boolean;
  children: React.ReactNode;
}) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      onClick={onClick}
      className={cn(
        "grid h-full w-11 place-items-center text-fg-muted transition-colors focus-ring",
        danger ? "hover:bg-danger hover:text-white" : "hover:bg-surface-2 hover:text-fg",
      )}
    >
      {children}
    </button>
  );
}
