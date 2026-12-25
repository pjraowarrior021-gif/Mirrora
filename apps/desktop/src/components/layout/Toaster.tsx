import { CircleCheckBig, Info, OctagonX, TriangleExclamationPoint, X } from "lucide-react";
import { useAppStore } from "@/store/app";
import { cn } from "@/lib/cn";
import type { Toast } from "@/lib/types";

const TONE: Record<Toast["kind"], { icon: typeof Info; ring: string; iconColor: string }> = {
  info: { icon: Info, ring: "border-info/30", iconColor: "text-info bg-info-soft" },
  success: { icon: CircleCheckBig, ring: "border-success/30", iconColor: "text-success bg-success-soft" },
  warning: { icon: TriangleExclamationPoint, ring: "border-warning/35", iconColor: "text-warning bg-warning-soft" },
  error: { icon: OctagonX, ring: "border-danger/35", iconColor: "text-danger bg-danger-soft" },
};

export function Toaster() {
  const toasts = useAppStore((s) => s.toasts);
  const dismiss = useAppStore((s) => s.dismissToast);
  if (toasts.length === 0) return null;
  return (
    <div
      aria-live="polite"
      aria-atomic="false"
      className="pointer-events-none fixed bottom-4 right-4 z-[90] flex w-[min(380px,calc(100vw-2rem))] flex-col gap-2"
    >
      {toasts.map((t) => {
        const tone = TONE[t.kind] ?? TONE.info;
        const Icon = tone.icon;
        return (
          <div
            key={t.id}
            role={t.kind === "error" ? "alert" : "status"}
            className={cn(
              "glass pointer-events-auto flex animate-rise items-start gap-3 rounded-2xl px-3.5 py-3 shadow-pop",
              tone.ring,
            )}
          >
            <span className={cn("mt-0.5 grid size-7 shrink-0 place-items-center rounded-lg", tone.iconColor)}>
              <Icon className="size-4" />
            </span>
            <div className="min-w-0 flex-1">
              <p className="text-[13px] font-bold leading-snug text-fg">{t.title}</p>
              {t.message ? (
                <p className="mt-0.5 break-words text-xs leading-relaxed text-fg-muted">{t.message}</p>
              ) : null}
            </div>
            <button
              type="button"
              aria-label="Dismiss notification"
              onClick={() => dismiss(t.id)}
              className="focus-ring -mr-1 -mt-0.5 grid size-6 shrink-0 place-items-center rounded-md text-fg-subtle transition-colors hover:bg-surface-2 hover:text-fg"
            >
              <X className="size-3.5" />
            </button>
          </div>
        );
      })}
    </div>
  );
}
