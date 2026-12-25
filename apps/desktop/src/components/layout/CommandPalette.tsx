import * as React from "react";
import { createPortal } from "react-dom";
import {
  CircleStop,
  Moon,
  Radio,
  RefreshCw,
  Search,
  Siren,
  Smartphone,
  Sun,
} from "lucide-react";
import type { LucideIcon } from "lucide-react";
import { useAppStore } from "@/store/app";
import { PAGES } from "@/lib/nav";
import { api, errorText } from "@/lib/api";
import { engagePrivacyLock, refreshDevices } from "@/lib/actions";
import { deviceKindLabel } from "@/lib/constants";
import { Kbd } from "@/components/ui/primitives";
import { cn } from "@/lib/cn";

interface PaletteItem {
  id: string;
  section: "Pages" | "Devices" | "Commands";
  label: string;
  hint?: string;
  icon: LucideIcon;
  keywords: string;
  run: () => void | Promise<void>;
}

export function CommandPalette() {
  const open = useAppStore((s) => s.paletteOpen);
  const setPaletteOpen = useAppStore((s) => s.setPaletteOpen);
  const setPage = useAppStore((s) => s.setPage);
  const openDevice = useAppStore((s) => s.openDevice);
  const devices = useAppStore((s) => s.devices);
  const mirrors = useAppStore((s) => s.mirrors);
  const link = useAppStore((s) => s.link);
  const theme = useAppStore((s) => s.settings.theme);
  const updateSettings = useAppStore((s) => s.updateSettings);
  const pushToast = useAppStore((s) => s.pushToast);
  const privacyLocked = useAppStore((s) => s.privacy.locked);

  const [query, setQuery] = React.useState("");
  const [active, setActive] = React.useState(0);
  const inputRef = React.useRef<HTMLInputElement>(null);
  const listRef = React.useRef<HTMLDivElement>(null);

  const close = React.useCallback(() => setPaletteOpen(false), [setPaletteOpen]);

  React.useEffect(() => {
    if (!open) return;
    setQuery("");
    setActive(0);
    const t = window.setTimeout(() => inputRef.current?.focus(), 20);
    return () => window.clearTimeout(t);
  }, [open]);

  const items = React.useMemo<PaletteItem[]>(() => {
    const pages: PaletteItem[] = PAGES.map((p) => ({
      id: `page:${p.id}`,
      section: "Pages",
      label: p.label,
      hint: p.description,
      icon: p.icon,
      keywords: `${p.label} ${p.description} ${p.keywords.join(" ")} ${p.id}`.toLowerCase(),
      run: () => setPage(p.id),
    }));

    const deviceItems: PaletteItem[] = devices.map((d) => ({
      id: `device:${d.id}`,
      section: "Devices",
      label: d.alias || d.name,
      hint: `${deviceKindLabel(d.kind)} · ${d.online ? "Online" : d.status === "unauthorized" ? "Unauthorized" : "Offline"} · ${d.trust}`,
      icon: Smartphone,
      keywords: `${d.alias ?? ""} ${d.name} ${d.model ?? ""} ${d.serial ?? ""} ${d.address ?? ""} ${d.id} ${d.kind} ${d.transport}`.toLowerCase(),
      run: () => openDevice(d.id),
    }));

    const commands: PaletteItem[] = [
      {
        id: "cmd:refresh",
        section: "Commands",
        label: "Refresh devices",
        hint: "Ask ADB for a fresh device list",
        icon: RefreshCw,
        keywords: "refresh rescan devices adb reload",
        run: () => refreshDevices(),
      },
      {
        id: "cmd:theme",
        section: "Commands",
        label: theme === "dark" ? "Switch to light theme" : "Switch to dark theme",
        icon: theme === "dark" ? Sun : Moon,
        keywords: "theme dark light appearance toggle",
        run: () => updateSettings({ theme: theme === "dark" ? "light" : "dark" }),
      },
      {
        id: "cmd:lock",
        section: "Commands",
        label: "Engage Emergency Privacy Lock",
        hint: "Stop mirrors, pause transfers, stop Link, disable clipboard sync",
        icon: Siren,
        keywords: "privacy lock emergency panic stop kill",
        run: () => engagePrivacyLock(),
      },
      link.running
        ? {
            id: "cmd:link-stop",
            section: "Commands",
            label: "Stop MIRRORA Link listener",
            icon: Radio,
            keywords: "link listener stop server network",
            run: async () => {
              try {
                const next = await api.linkStopServer();
                useAppStore.getState().setLink(next);
                pushToast({ kind: "info", title: "Link listener stopped" });
              } catch (err) {
                pushToast({ kind: "error", title: "Could not stop the Link listener", message: errorText(err) });
              }
            },
          }
        : {
            id: "cmd:link-start",
            section: "Commands",
            label: "Start MIRRORA Link listener",
            hint: "Opt-in TLS listener on your local network",
            icon: Radio,
            keywords: "link listener start server network pair",
            run: async () => {
              try {
                const next = await api.linkStartServer();
                useAppStore.getState().setLink(next);
                pushToast({ kind: "success", title: "Link listener started", message: `Listening on port ${next.port}.` });
              } catch (err) {
                pushToast({ kind: "error", title: "Could not start the Link listener", message: errorText(err) });
              }
            },
          },
      ...(mirrors.length > 0
        ? [
            {
              id: "cmd:stop-mirrors",
              section: "Commands" as const,
              label: "Stop all mirror sessions",
              hint: `${mirrors.length} running`,
              icon: CircleStop,
              keywords: "stop all mirrors sessions scrcpy",
              run: async () => {
                try {
                  await api.stopAllMirrors();
                  pushToast({ kind: "info", title: "All mirror sessions stopped" });
                } catch (err) {
                  pushToast({ kind: "error", title: "Could not stop mirrors", message: errorText(err) });
                }
              },
            },
          ]
        : []),
    ];

    return privacyLocked ? pages : [...pages, ...deviceItems, ...commands];
  }, [devices, mirrors.length, link.running, theme, privacyLocked, setPage, openDevice, updateSettings, pushToast]);

  const filtered = React.useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return items;
    const tokens = q.split(/\s+/);
    return items.filter((it) => tokens.every((t) => it.keywords.includes(t)));
  }, [items, query]);

  React.useEffect(() => {
    setActive((a) => Math.min(a, Math.max(0, filtered.length - 1)));
  }, [filtered.length]);

  React.useEffect(() => {
    if (!open) return;
    const el = listRef.current?.querySelector<HTMLElement>(`[data-index="${active}"]`);
    el?.scrollIntoView({ block: "nearest" });
  }, [active, open]);

  if (!open) return null;

  const execute = (item: PaletteItem | undefined) => {
    if (!item) return;
    close();
    void Promise.resolve(item.run()).catch((err) => {
      pushToast({ kind: "error", title: "Command failed", message: errorText(err) });
    });
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      close();
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      setActive((a) => (filtered.length ? (a + 1) % filtered.length : 0));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setActive((a) => (filtered.length ? (a - 1 + filtered.length) % filtered.length : 0));
    } else if (e.key === "Enter") {
      e.preventDefault();
      execute(filtered[active]);
    }
  };

  let lastSection = "";
  return createPortal(
    <div
      className="fixed inset-0 z-[85] flex items-start justify-center px-4 pt-[11vh]"
      role="presentation"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) close();
      }}
    >
      <div aria-hidden="true" className="fixed inset-0 bg-black/55 backdrop-blur-[5px] animate-fade-in" />
      <div
        role="dialog"
        aria-modal="true"
        aria-label="Command palette"
        onKeyDown={onKeyDown}
        className="relative z-10 w-full max-w-xl animate-pop overflow-hidden rounded-panel border border-line-strong bg-surface shadow-pop"
      >
        <div className="flex items-center gap-3 border-b border-line px-4">
          <Search className="size-[18px] shrink-0 text-fg-subtle" />
          <input
            ref={inputRef}
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              setActive(0);
            }}
            placeholder="Search pages, devices and commands…"
            aria-label="Search pages, devices and commands"
            className="h-13 flex-1 bg-transparent text-[15px] font-medium text-fg outline-none placeholder:text-fg-subtle"
            autoComplete="off"
            spellCheck={false}
          />
          <Kbd>Esc</Kbd>
        </div>

        <div ref={listRef} className="max-h-[52vh] overflow-y-auto px-2 py-2" role="listbox" aria-label="Results">
          {filtered.length === 0 ? (
            <div className="px-4 py-10 text-center">
              <p className="text-sm font-semibold text-fg">No matches</p>
              <p className="mt-1 text-xs text-fg-muted">
                Try a page name like “mirror”, a device name or a command like “refresh”.
              </p>
            </div>
          ) : (
            filtered.map((item, idx) => {
              const showHeader = item.section !== lastSection;
              lastSection = item.section;
              const Icon = item.icon;
              return (
                <React.Fragment key={item.id}>
                  {showHeader ? (
                    <p className="px-3 pb-1 pt-3 text-[10.5px] font-bold uppercase tracking-[0.14em] text-fg-subtle first:pt-1.5">
                      {item.section}
                    </p>
                  ) : null}
                  <button
                    type="button"
                    role="option"
                    aria-selected={idx === active}
                    data-index={idx}
                    onMouseMove={() => {
                      if (active !== idx) setActive(idx);
                    }}
                    onClick={() => execute(item)}
                    className={cn(
                      "flex w-full items-center gap-3 rounded-xl px-3 py-2 text-left transition-colors",
                      idx === active ? "bg-primary-soft" : "hover:bg-surface-2/70",
                    )}
                  >
                    <span
                      className={cn(
                        "grid size-8 shrink-0 place-items-center rounded-[10px] border",
                        idx === active
                          ? "border-primary/30 bg-primary-soft text-primary-strong"
                          : "border-line bg-surface-2 text-fg-muted",
                      )}
                    >
                      <Icon className="size-4" />
                    </span>
                    <span className="min-w-0 flex-1">
                      <span className="block truncate text-[13px] font-semibold text-fg">{item.label}</span>
                      {item.hint ? (
                        <span className="block truncate text-[11.5px] text-fg-subtle">{item.hint}</span>
                      ) : null}
                    </span>
                    {idx === active ? (
                      <span className="flex shrink-0 items-center gap-1 text-[10.5px] font-semibold text-fg-subtle">
                        <Kbd>↵</Kbd>
                      </span>
                    ) : null}
                  </button>
                </React.Fragment>
              );
            })
          )}
        </div>

        <div className="flex items-center justify-between gap-3 border-t border-line bg-bg-elev/60 px-4 py-2.5 text-[11px] text-fg-subtle">
          <span className="flex items-center gap-3">
            <span className="flex items-center gap-1">
              <Kbd>↑</Kbd>
              <Kbd>↓</Kbd> navigate
            </span>
            <span className="flex items-center gap-1">
              <Kbd>↵</Kbd> open
            </span>
          </span>
          <span className="flex items-center gap-1">
            <Kbd>Ctrl</Kbd>
            <Kbd>⇧</Kbd>
            <Kbd>L</Kbd> privacy lock
          </span>
        </div>
      </div>
    </div>,
    document.body,
  );
}
