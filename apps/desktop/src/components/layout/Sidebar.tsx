import * as React from "react";
import { ChevronDown, ChevronRight, ShieldCheck, Siren, TriangleExclamationPoint } from "lucide-react";
import { useAppStore } from "@/store/app";
import { PAGES } from "@/lib/nav";
import { cn } from "@/lib/cn";
import { Kbd, StatusDot } from "@/components/ui/primitives";
import { engagePrivacyLock } from "@/lib/actions";

const MIN_WIDTH = 212;
const MAX_WIDTH = 360;

export function Sidebar() {
  const page = useAppStore((s) => s.page);
  const setPage = useAppStore((s) => s.setPage);
  const settings = useAppStore((s) => s.settings);
  const updateSettings = useAppStore((s) => s.updateSettings);
  const devices = useAppStore((s) => s.devices);
  const mirrors = useAppStore((s) => s.mirrors);
  const transfers = useAppStore((s) => s.transfers);
  const link = useAppStore((s) => s.link);
  const devApprovals = useAppStore((s) => s.devApprovals);
  const workflows = useAppStore((s) => s.workflows);
  const tools = useAppStore((s) => s.tools);
  const adbError = useAppStore((s) => s.adbError);
  const privacy = useAppStore((s) => s.privacy);
  const version = useAppStore((s) => s.version);

  const [width, setWidth] = React.useState(settings.sidebarWidth);
  const PRIMARY_IDS = React.useMemo(() => new Set(["overview", "mirror", "files", "security"]), []);
  const [moreOpen, setMoreOpen] = React.useState(() => !PRIMARY_IDS.has(page));
  const drag = React.useRef<{ startX: number; startW: number } | null>(null);

  React.useEffect(() => {
    if (!PRIMARY_IDS.has(page)) setMoreOpen(true);
  }, [PRIMARY_IDS, page]);

  React.useEffect(() => {
    setWidth(settings.sidebarWidth);
  }, [settings.sidebarWidth]);

  const online = devices.filter((d) => d.online).length;
  const activeMirrors = mirrors.length;
  const activeTransfers = transfers.filter((t) => t.status === "active" || t.status === "queued" || t.status === "paused").length;
  const pendingDev = devApprovals.filter((a) => a.decision === "pending" && a.expiresAt > Date.now()).length;
  const enabledWorkflows = workflows.filter((w) => w.enabled && w.trigger.type !== "manual").length;
  const pendingApprovals = link.pendingApprovals.length;
  const adbTool = tools.find((t) => t.name.toLowerCase() === "adb" || t.name.toLowerCase().includes("adb"));
  const adbOk = !adbError && (adbTool ? adbTool.available : true);

  const badges: Partial<Record<string, { count: number; tone: "primary" | "warning" | "success" }>> = {
    devices: online > 0 ? { count: online, tone: "success" } : undefined,
    connectivity: pendingApprovals > 0 ? { count: pendingApprovals, tone: "warning" } : undefined,
    mirror: activeMirrors > 0 ? { count: activeMirrors, tone: "primary" } : undefined,
    files: activeTransfers > 0 ? { count: activeTransfers, tone: "primary" } : undefined,
    automation: enabledWorkflows > 0 ? { count: enabledWorkflows, tone: "primary" } : undefined,
    developer: pendingDev > 0 ? { count: pendingDev, tone: "warning" } : undefined,
  };

  const onResizeStart = (e: React.PointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    (e.target as HTMLElement).setPointerCapture(e.pointerId);
    drag.current = { startX: e.clientX, startW: width };
  };
  const onResizeMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!drag.current) return;
    const next = Math.round(Math.min(MAX_WIDTH, Math.max(MIN_WIDTH, drag.current.startW + (e.clientX - drag.current.startX))));
    setWidth(next);
  };
  const onResizeEnd = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!drag.current) return;
    const final = Math.round(Math.min(MAX_WIDTH, Math.max(MIN_WIDTH, drag.current.startW + (e.clientX - drag.current.startX))));
    drag.current = null;
    try {
      (e.target as HTMLElement).releasePointerCapture(e.pointerId);
    } catch {
      // Pointer capture may already be released.
    }
    if (final !== settings.sidebarWidth) void updateSettings({ sidebarWidth: final });
  };

  return (
    <aside
      className="relative z-20 flex shrink-0 flex-col border-r border-line bg-bg-elev/80"
      style={{ width }}
      aria-label="Primary navigation"
    >
      <nav className="flex-1 overflow-y-auto px-2.5 pb-3 pt-3">
        <ul className="flex flex-col gap-1">
          {PAGES.filter((p) => PRIMARY_IDS.has(p.id)).map((item) => {
            const active = item.id === page;
            const Icon = item.icon;
            const badge = badges[item.id];
            const label =
              item.id === "overview"
                ? "Home"
                : item.id === "mirror"
                  ? "Mirror"
                  : item.id === "files"
                    ? "Files"
                    : "Security";
            return (
              <li key={item.id}>
                <button
                  type="button"
                  onClick={() => setPage(item.id)}
                  aria-current={active ? "page" : undefined}
                  className={cn(
                    "focus-ring group relative flex h-10 w-full items-center gap-3 rounded-[10px] px-3 text-left text-[13.5px] font-semibold transition-colors duration-150",
                    active
                      ? "bg-primary-soft text-fg"
                      : "text-fg-muted hover:bg-surface-2/70 hover:text-fg",
                  )}
                >
                  {active ? (
                    <span
                      aria-hidden="true"
                      className="absolute left-0 top-1/2 h-5 w-[3px] -translate-y-1/2 rounded-r-full bg-primary shadow-[0_0_10px_var(--primary)]"
                    />
                  ) : null}
                  <Icon
                    className={cn(
                      "size-[18px] shrink-0 transition-colors",
                      active ? "text-primary-strong" : "text-fg-subtle group-hover:text-fg-muted",
                    )}
                  />
                  <span className="min-w-0 flex-1 truncate">{label}</span>
                  {badge ? (
                    <span
                      className={cn(
                        "min-w-5 rounded-md px-1.5 py-0.5 text-center text-[10.5px] font-bold leading-none",
                        badge.tone === "warning"
                          ? "bg-warning-soft text-warning"
                          : badge.tone === "success"
                            ? "bg-success-soft text-success"
                            : "bg-primary text-primary-fg",
                      )}
                    >
                      {badge.count}
                    </span>
                  ) : null}
                </button>
              </li>
            );
          })}
        </ul>

        <div className="mt-5 border-t border-line/70 pt-3">
          <button
            type="button"
            onClick={() => setMoreOpen((v) => !v)}
            aria-expanded={moreOpen}
            className="focus-ring flex w-full items-center justify-between rounded-lg px-2.5 py-1.5 text-[11px] font-bold uppercase tracking-[0.12em] text-fg-subtle transition-colors hover:bg-surface-2/50 hover:text-fg-muted"
          >
            <span>More tools</span>
            {moreOpen ? <ChevronDown className="size-3.5" /> : <ChevronRight className="size-3.5" />}
          </button>

          {moreOpen ? (
            <ul className="mt-1.5 flex flex-col gap-0.5">
              {PAGES.filter((p) => !PRIMARY_IDS.has(p.id)).map((item) => {
                const active = item.id === page;
                const Icon = item.icon;
                const badge = badges[item.id];
                return (
                  <li key={item.id}>
                    <button
                      type="button"
                      onClick={() => setPage(item.id)}
                      aria-current={active ? "page" : undefined}
                      className={cn(
                        "focus-ring group relative flex h-8.5 w-full items-center gap-2.5 rounded-[10px] px-2.5 text-left text-[12.5px] font-semibold transition-colors duration-150",
                        active
                          ? "bg-primary-soft text-fg"
                          : "text-fg-muted hover:bg-surface-2/70 hover:text-fg",
                      )}
                    >
                      <Icon
                        className={cn(
                          "size-[16px] shrink-0 transition-colors",
                          active ? "text-primary-strong" : "text-fg-subtle group-hover:text-fg-muted",
                        )}
                      />
                      <span className="min-w-0 flex-1 truncate">{item.label}</span>
                      {badge ? (
                        <span
                          className={cn(
                            "min-w-5 rounded-md px-1.5 py-0.5 text-center text-[10px] font-bold leading-none",
                            badge.tone === "warning"
                              ? "bg-warning-soft text-warning"
                              : badge.tone === "success"
                                ? "bg-success-soft text-success"
                                : "bg-primary text-primary-fg",
                          )}
                        >
                          {badge.count}
                        </span>
                      ) : null}
                    </button>
                  </li>
                );
              })}
            </ul>
          ) : null}
        </div>
      </nav>

      <div className="border-t border-line px-3 pb-3 pt-3">
        <div className="mb-2.5 grid grid-cols-2 gap-1.5">
          <button
            type="button"
            onClick={() => setPage("connectivity")}
            title={adbError ?? (adbOk ? "ADB tool detected" : "ADB tool not found")}
            className="focus-ring flex min-w-0 items-center gap-1.5 rounded-lg border border-line bg-surface-2/60 px-2 py-1.5 text-left text-[11px] font-semibold text-fg-muted transition-colors hover:border-line-strong hover:text-fg"
          >
            {adbOk ? (
              <StatusDot tone="success" />
            ) : (
              <TriangleExclamationPoint className="size-3 shrink-0 text-warning" />
            )}
            <span className="truncate">ADB {adbOk ? "ready" : "check"}</span>
          </button>
          <button
            type="button"
            onClick={() => setPage("connectivity")}
            title={link.running ? "MIRRORA Link listener is running" : "MIRRORA Link listener is stopped"}
            className="focus-ring flex min-w-0 items-center gap-1.5 rounded-lg border border-line bg-surface-2/60 px-2 py-1.5 text-left text-[11px] font-semibold text-fg-muted transition-colors hover:border-line-strong hover:text-fg"
          >
            <StatusDot tone={link.running ? "success" : "neutral"} pulse={link.running} />
            <span className="truncate">Link {link.running ? "live" : "off"}</span>
          </button>
        </div>

        <button
          type="button"
          onClick={() => void engagePrivacyLock()}
          disabled={privacy.locked}
          title="Emergency Privacy Lock (Ctrl+Shift+L)"
          className="focus-ring group flex w-full items-center gap-2.5 rounded-xl border border-danger/25 bg-danger-soft px-3 py-2.5 text-left transition-colors hover:bg-danger/20 disabled:opacity-50"
        >
          <span className="grid size-8 shrink-0 place-items-center rounded-[10px] bg-danger/15 text-danger">
            <Siren className="size-4" />
          </span>
          <span className="min-w-0 flex-1">
            <span className="block text-xs font-bold text-danger">Privacy Lock</span>
            <span className="block truncate text-[10.5px] text-fg-subtle">Cut remote access now</span>
          </span>
          <Kbd className="border-danger/25 bg-transparent text-danger/80">⌃⇧L</Kbd>
        </button>

        <div className="mt-2.5 flex items-center justify-between px-1 text-[10.5px] text-fg-subtle">
          <span className="inline-flex items-center gap-1.5">
            <ShieldCheck className="size-3.5" />
            Local-first
          </span>
          {version ? <span className="font-mono">v{version}</span> : null}
        </div>
      </div>

      <div
        role="separator"
        aria-orientation="vertical"
        aria-label="Resize sidebar"
        onPointerDown={onResizeStart}
        onPointerMove={onResizeMove}
        onPointerUp={onResizeEnd}
        onPointerCancel={onResizeEnd}
        onDoubleClick={() => void updateSettings({ sidebarWidth: 248 })}
        className="absolute inset-y-0 -right-[3px] z-30 w-[6px] cursor-col-resize touch-none after:absolute after:inset-y-0 after:left-[2px] after:w-px after:bg-transparent after:transition-colors hover:after:bg-primary/60"
      />
    </aside>
  );
}
