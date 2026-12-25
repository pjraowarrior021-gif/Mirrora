import * as React from "react";
import type { LucideIcon } from "lucide-react";
import { Check, Copy, LoaderCircle, TriangleExclamationPoint } from "lucide-react";
import { cn } from "@/lib/cn";
import { supportMeta, ALERT_TONE_CLASS } from "@/lib/constants";
import { copyText } from "@/lib/clipboard";

/* ------------------------------------------------------------------ Card */

export function Card({
  className,
  interactive,
  ...props
}: React.HTMLAttributes<HTMLDivElement> & { interactive?: boolean }) {
  return (
    <div
      className={cn(
        "panel",
        interactive &&
          "transition-[border-color,box-shadow,transform] duration-200 hover:-translate-y-px hover:border-line-strong",
        className,
      )}
      {...props}
    />
  );
}

export function CardHeader({
  title,
  description,
  icon: Icon,
  action,
  className,
}: {
  title: React.ReactNode;
  description?: React.ReactNode;
  icon?: LucideIcon;
  action?: React.ReactNode;
  className?: string;
}) {
  return (
    <div className={cn("flex items-start justify-between gap-3", className)}>
      <div className="flex min-w-0 items-start gap-3">
        {Icon ? (
          <span className="mt-0.5 grid size-8 shrink-0 place-items-center rounded-[10px] border border-line bg-surface-2 text-primary-strong">
            <Icon className="size-4" />
          </span>
        ) : null}
        <div className="min-w-0">
          <h3 className="text-[13.5px] font-bold tracking-[-0.01em] text-fg">{title}</h3>
          {description ? (
            <p className="mt-0.5 text-xs leading-relaxed text-fg-muted">{description}</p>
          ) : null}
        </div>
      </div>
      {action ? <div className="flex shrink-0 items-center gap-1.5">{action}</div> : null}
    </div>
  );
}

/* ----------------------------------------------------------------- Badge */

type Tone = "neutral" | "primary" | "success" | "warning" | "danger" | "info" | "muted" | "outline";

const BADGE_TONES: Record<Tone, string> = {
  neutral: "border-line bg-surface-2 text-fg-muted",
  primary: "border-primary/25 bg-primary-soft text-primary-strong",
  success: "border-success/25 bg-success-soft text-success",
  warning: "border-warning/25 bg-warning-soft text-warning",
  danger: "border-danger/25 bg-danger-soft text-danger",
  info: "border-info/25 bg-info-soft text-info",
  muted: "border-transparent bg-surface-2 text-fg-subtle",
  outline: "border-line-strong bg-transparent text-fg-muted",
};

export function Badge({
  tone = "neutral",
  className,
  children,
  ...props
}: React.HTMLAttributes<HTMLSpanElement> & { tone?: Tone }) {
  return (
    <span
      className={cn(
        "inline-flex items-center gap-1 whitespace-nowrap rounded-md border px-1.5 py-0.5 text-[11px] font-semibold leading-none [&_svg]:size-3",
        BADGE_TONES[tone],
        className,
      )}
      {...props}
    >
      {children}
    </span>
  );
}

export function SupportBadge({ status, className }: { status: string; className?: string }) {
  const meta = supportMeta(status);
  return (
    <Badge tone={meta.tone} className={className} title={meta.description}>
      {meta.label}
    </Badge>
  );
}

export function StatusDot({
  tone = "neutral",
  pulse,
  className,
}: {
  tone?: "success" | "warning" | "danger" | "neutral" | "primary" | "info";
  pulse?: boolean;
  className?: string;
}) {
  const color =
    tone === "success"
      ? "bg-success"
      : tone === "warning"
        ? "bg-warning"
        : tone === "danger"
          ? "bg-danger"
          : tone === "primary"
            ? "bg-primary"
            : tone === "info"
              ? "bg-info"
              : "bg-fg-subtle";
  return (
    <span
      aria-hidden="true"
      className={cn(
        "inline-block size-2 shrink-0 rounded-full",
        color,
        pulse && "animate-pulse-ring",
        className,
      )}
    />
  );
}

/* ---------------------------------------------------------------- Inputs */

const fieldBase =
  "w-full rounded-[10px] border border-line bg-bg-elev px-3 text-sm text-fg shadow-[inset_0_1px_0_rgb(255_255_255/0.02)] transition-[border-color,box-shadow] duration-150 placeholder:text-fg-subtle hover:border-line-strong focus:border-primary/60 focus:outline-none focus:ring-2 focus:ring-primary/25 disabled:cursor-not-allowed disabled:opacity-50";

export const Input = React.forwardRef<HTMLInputElement, React.InputHTMLAttributes<HTMLInputElement>>(
  ({ className, ...props }, ref) => (
    <input ref={ref} className={cn(fieldBase, "h-9", className)} {...props} />
  ),
);
Input.displayName = "Input";

export const Textarea = React.forwardRef<
  HTMLTextAreaElement,
  React.TextareaHTMLAttributes<HTMLTextAreaElement>
>(({ className, ...props }, ref) => (
  <textarea ref={ref} className={cn(fieldBase, "min-h-20 py-2 leading-relaxed", className)} {...props} />
));
Textarea.displayName = "Textarea";

export const Select = React.forwardRef<
  HTMLSelectElement,
  React.SelectHTMLAttributes<HTMLSelectElement>
>(({ className, children, ...props }, ref) => (
  <select
    ref={ref}
    className={cn(
      fieldBase,
      "h-9 appearance-none bg-[length:14px] bg-[right_10px_center] bg-no-repeat pr-8",
      className,
    )}
    style={{
      backgroundImage:
        "url(\"data:image/svg+xml;utf8,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%239aa3b7' stroke-width='2.4' stroke-linecap='round' stroke-linejoin='round'><path d='m6 9 6 6 6-6'/></svg>\")",
    }}
    {...props}
  >
    {children}
  </select>
));
Select.displayName = "Select";

export function Label({
  className,
  ...props
}: React.LabelHTMLAttributes<HTMLLabelElement>) {
  return (
    <label
      className={cn("text-xs font-semibold text-fg-muted", className)}
      {...props}
    />
  );
}

export function Field({
  label,
  hint,
  error,
  htmlFor,
  children,
  className,
}: {
  label?: React.ReactNode;
  hint?: React.ReactNode;
  error?: React.ReactNode;
  htmlFor?: string;
  children: React.ReactNode;
  className?: string;
}) {
  return (
    <div className={cn("flex flex-col gap-1.5", className)}>
      {label ? <Label htmlFor={htmlFor}>{label}</Label> : null}
      {children}
      {error ? (
        <p className="text-xs text-danger">{error}</p>
      ) : hint ? (
        <p className="text-[11.5px] leading-relaxed text-fg-subtle">{hint}</p>
      ) : null}
    </div>
  );
}

/* ---------------------------------------------------------------- Switch */

export function Switch({
  checked,
  onCheckedChange,
  disabled,
  label,
  className,
  id,
}: {
  checked: boolean;
  onCheckedChange: (next: boolean) => void;
  disabled?: boolean;
  label?: string;
  className?: string;
  id?: string;
}) {
  return (
    <button
      id={id}
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={() => onCheckedChange(!checked)}
      className={cn(
        "focus-ring relative inline-flex h-[22px] w-[38px] shrink-0 items-center rounded-full border transition-colors duration-200 disabled:cursor-not-allowed disabled:opacity-45",
        checked
          ? "border-primary/60 bg-primary shadow-[0_0_16px_-4px_var(--primary)]"
          : "border-line-strong bg-surface-3",
        className,
      )}
    >
      <span
        aria-hidden="true"
        className={cn(
          "inline-block size-4 rounded-full bg-white shadow-sm transition-transform duration-200",
          checked ? "translate-x-[17px]" : "translate-x-[3px]",
        )}
      />
    </button>
  );
}

/** A settings row with a title, description and trailing control. */
export function ToggleRow({
  title,
  description,
  checked,
  onCheckedChange,
  disabled,
  badge,
  className,
}: {
  title: React.ReactNode;
  description?: React.ReactNode;
  checked: boolean;
  onCheckedChange: (next: boolean) => void;
  disabled?: boolean;
  badge?: React.ReactNode;
  className?: string;
}) {
  return (
    <div
      className={cn(
        "flex items-start justify-between gap-4 rounded-xl border border-line bg-surface-2/50 px-3.5 py-3",
        className,
      )}
    >
      <div className="min-w-0">
        <div className="flex flex-wrap items-center gap-2 text-[13px] font-semibold text-fg">
          {title}
          {badge}
        </div>
        {description ? (
          <p className="mt-0.5 text-xs leading-relaxed text-fg-muted">{description}</p>
        ) : null}
      </div>
      <Switch checked={checked} onCheckedChange={onCheckedChange} disabled={disabled} label={typeof title === "string" ? title : "Toggle"} className="mt-0.5" />
    </div>
  );
}

/* -------------------------------------------------------------- Progress */

export function Progress({
  value,
  tone = "primary",
  className,
  indeterminate,
}: {
  value: number;
  tone?: "primary" | "success" | "warning" | "danger" | "info";
  className?: string;
  indeterminate?: boolean;
}) {
  const clamped = Math.max(0, Math.min(100, value));
  const bar =
    tone === "success"
      ? "bg-success"
      : tone === "warning"
        ? "bg-warning"
        : tone === "danger"
          ? "bg-danger"
          : tone === "info"
            ? "bg-info"
            : "bg-gradient-to-r from-primary to-accent";
  return (
    <div
      role="progressbar"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={indeterminate ? undefined : Math.round(clamped)}
      className={cn("h-1.5 w-full overflow-hidden rounded-full bg-surface-3", className)}
    >
      <div
        className={cn(
          "h-full rounded-full transition-[width] duration-300 ease-out",
          bar,
          indeterminate && "w-1/2 animate-pulse",
        )}
        style={indeterminate ? undefined : { width: `${clamped}%` }}
      />
    </div>
  );
}

/* ----------------------------------------------------------- Misc atoms */

export function Spinner({ className }: { className?: string }) {
  return <LoaderCircle aria-hidden="true" className={cn("size-4 animate-spin text-fg-muted", className)} />;
}

export function Kbd({ children, className }: { children: React.ReactNode; className?: string }) {
  return (
    <kbd
      className={cn(
        "inline-flex h-5 min-w-5 items-center justify-center rounded-[6px] border border-line-strong bg-surface-2 px-1.5 font-mono text-[10.5px] font-medium text-fg-muted",
        className,
      )}
    >
      {children}
    </kbd>
  );
}

export function Separator({ className }: { className?: string }) {
  return <div role="separator" className={cn("h-px w-full bg-line", className)} />;
}

export function EmptyState({
  icon: Icon,
  title,
  description,
  action,
  className,
  compact,
}: {
  icon: LucideIcon;
  title: React.ReactNode;
  description?: React.ReactNode;
  action?: React.ReactNode;
  className?: string;
  compact?: boolean;
}) {
  return (
    <div
      className={cn(
        "flex flex-col items-center justify-center rounded-xl border border-dashed border-line-strong bg-surface-2/30 text-center",
        compact ? "gap-2 px-4 py-6" : "gap-3 px-6 py-10",
        className,
      )}
    >
      <span className="grid size-10 place-items-center rounded-xl border border-line bg-surface-2 text-fg-muted">
        <Icon className="size-[18px]" />
      </span>
      <div className="max-w-sm">
        <p className="text-[13.5px] font-bold text-fg">{title}</p>
        {description ? (
          <p className="mt-1 text-xs leading-relaxed text-fg-muted">{description}</p>
        ) : null}
      </div>
      {action ? <div className="mt-1 flex flex-wrap items-center justify-center gap-2">{action}</div> : null}
    </div>
  );
}

export function Alert({
  tone = "info",
  title,
  icon: Icon,
  children,
  action,
  className,
}: {
  tone?: "info" | "success" | "warning" | "danger" | "primary" | "muted";
  title?: React.ReactNode;
  icon?: LucideIcon;
  children?: React.ReactNode;
  action?: React.ReactNode;
  className?: string;
}) {
  return (
    <div
      role={tone === "danger" || tone === "warning" ? "alert" : undefined}
      className={cn(
        "flex items-start gap-2.5 rounded-xl border px-3.5 py-2.5 text-xs leading-relaxed",
        ALERT_TONE_CLASS[tone],
        className,
      )}
    >
      {Icon ? <Icon className="mt-0.5 size-4 shrink-0" /> : null}
      <div className="min-w-0 flex-1">
        {title ? <p className="font-bold">{title}</p> : null}
        {children ? <div className={cn(title && "mt-0.5", "text-fg-muted [&_strong]:text-fg")}>{children}</div> : null}
      </div>
      {action ? <div className="shrink-0">{action}</div> : null}
    </div>
  );
}

export function Stat({
  label,
  value,
  hint,
  icon: Icon,
  tone = "default",
  className,
}: {
  label: React.ReactNode;
  value: React.ReactNode;
  hint?: React.ReactNode;
  icon?: LucideIcon;
  tone?: "default" | "primary" | "success" | "warning" | "danger";
  className?: string;
}) {
  const iconTone =
    tone === "primary"
      ? "bg-primary-soft text-primary-strong border-primary/20"
      : tone === "success"
        ? "bg-success-soft text-success border-success/20"
        : tone === "warning"
          ? "bg-warning-soft text-warning border-warning/20"
          : tone === "danger"
            ? "bg-danger-soft text-danger border-danger/20"
            : "bg-surface-2 text-fg-muted border-line";
  return (
    <div className={cn("panel flex items-center gap-3 px-4 py-3.5", className)}>
      {Icon ? (
        <span className={cn("grid size-9 shrink-0 place-items-center rounded-xl border", iconTone)}>
          <Icon className="size-[17px]" />
        </span>
      ) : null}
      <div className="min-w-0">
        <p className="truncate text-[11px] font-semibold uppercase tracking-[0.1em] text-fg-subtle">{label}</p>
        <p className="mt-0.5 truncate text-xl font-extrabold leading-tight tracking-[-0.02em] text-fg">{value}</p>
        {hint ? <p className="mt-0.5 truncate text-[11.5px] text-fg-muted">{hint}</p> : null}
      </div>
    </div>
  );
}

export function Segmented<T extends string>({
  value,
  onChange,
  options,
  size = "md",
  className,
}: {
  value: T;
  onChange: (next: T) => void;
  options: { value: T; label: React.ReactNode; icon?: LucideIcon; disabled?: boolean; title?: string }[];
  size?: "sm" | "md";
  className?: string;
}) {
  return (
    <div
      role="tablist"
      className={cn(
        "inline-flex items-center gap-0.5 rounded-[11px] border border-line bg-surface-2/70 p-0.5",
        className,
      )}
    >
      {options.map((opt) => {
        const active = opt.value === value;
        const Icon = opt.icon;
        return (
          <button
            key={opt.value}
            type="button"
            role="tab"
            aria-selected={active}
            title={opt.title}
            disabled={opt.disabled}
            onClick={() => onChange(opt.value)}
            className={cn(
              "focus-ring inline-flex items-center gap-1.5 rounded-[9px] font-semibold transition-colors duration-150 disabled:opacity-40",
              size === "sm" ? "h-7 px-2.5 text-xs [&_svg]:size-3.5" : "h-8 px-3 text-[13px] [&_svg]:size-4",
              active
                ? "bg-surface text-fg shadow-[0_1px_0_rgb(255_255_255/0.06)_inset,0_4px_12px_-6px_rgb(0_0_0/0.6)]"
                : "text-fg-muted hover:text-fg",
            )}
          >
            {Icon ? <Icon /> : null}
            {opt.label}
          </button>
        );
      })}
    </div>
  );
}

export function Tabs({
  value,
  onChange,
  items,
  className,
}: {
  value: string;
  onChange: (id: string) => void;
  items: { id: string; label: string; icon?: LucideIcon; count?: number }[];
  className?: string;
}) {
  return (
    <div role="tablist" className={cn("flex items-center gap-1 overflow-x-auto border-b border-line", className)}>
      {items.map((it) => {
        const active = it.id === value;
        const Icon = it.icon;
        return (
          <button
            key={it.id}
            type="button"
            role="tab"
            aria-selected={active}
            onClick={() => onChange(it.id)}
            className={cn(
              "focus-ring relative -mb-px inline-flex h-10 items-center gap-2 whitespace-nowrap border-b-2 px-3 text-[13px] font-semibold transition-colors",
              active
                ? "border-primary text-fg"
                : "border-transparent text-fg-muted hover:text-fg",
            )}
          >
            {Icon ? <Icon className="size-4" /> : null}
            {it.label}
            {typeof it.count === "number" ? (
              <span
                className={cn(
                  "rounded-md px-1.5 py-0.5 text-[10.5px] font-bold leading-none",
                  active ? "bg-primary-soft text-primary-strong" : "bg-surface-2 text-fg-subtle",
                )}
              >
                {it.count}
              </span>
            ) : null}
          </button>
        );
      })}
    </div>
  );
}

/* ------------------------------------------------------------- Copy chip */

export function CopyButton({
  text,
  label = "Copy",
  className,
  size = "xs",
  variant = "ghost",
}: {
  text: string;
  label?: string;
  className?: string;
  size?: "icon-xs" | "icon-sm" | "xs" | "sm";
  variant?: "ghost" | "secondary" | "outline";
}) {
  const [copied, setCopied] = React.useState(false);
  const timer = React.useRef<number | null>(null);
  React.useEffect(
    () => () => {
      if (timer.current) window.clearTimeout(timer.current);
    },
    [],
  );
  return (
    <button
      type="button"
      title={label}
      aria-label={label}
      className={cn(
        "focus-ring inline-flex items-center justify-center gap-1.5 rounded-lg font-semibold text-fg-muted transition-colors hover:bg-surface-2 hover:text-fg",
        size === "icon-xs" && "size-7",
        size === "icon-sm" && "size-8",
        size === "xs" && "h-7 px-2 text-xs",
        size === "sm" && "h-8 px-2.5 text-xs",
        variant === "secondary" && "border border-line bg-surface-2",
        variant === "outline" && "border border-line-strong",
        className,
      )}
      onClick={async (e) => {
        e.stopPropagation();
        const ok = await copyText(text);
        if (ok) {
          setCopied(true);
          if (timer.current) window.clearTimeout(timer.current);
          timer.current = window.setTimeout(() => setCopied(false), 1600);
        }
      }}
    >
      {copied ? <Check className="size-3.5 text-success" /> : <Copy className="size-3.5" />}
      {size === "xs" || size === "sm" ? <span>{copied ? "Copied" : label}</span> : null}
    </button>
  );
}

/** Inline notice used to mark capabilities that are not available. */
export function HonestNote({
  children,
  icon: Icon = TriangleExclamationPoint,
  className,
}: {
  children: React.ReactNode;
  icon?: LucideIcon;
  className?: string;
}) {
  return (
    <p className={cn("flex items-start gap-1.5 text-[11.5px] leading-relaxed text-fg-subtle", className)}>
      <Icon className="mt-[2px] size-3.5 shrink-0" />
      <span>{children}</span>
    </p>
  );
}

export function DeviceAvatar({
  kind,
  online,
  size = "md",
  className,
}: {
  kind: string;
  online?: boolean;
  size?: "sm" | "md" | "lg";
  className?: string;
}) {
  const dims = size === "sm" ? "size-8 rounded-[10px] [&_svg]:size-4" : size === "lg" ? "size-12 rounded-2xl [&_svg]:size-6" : "size-10 rounded-xl [&_svg]:size-5";
  return (
    <span
      className={cn(
        "relative grid shrink-0 place-items-center border border-line bg-gradient-to-br from-surface-3 to-surface-2 text-fg",
        dims,
        className,
      )}
    >
      <DeviceGlyph kind={kind} />
      {online !== undefined ? (
        <span
          aria-hidden="true"
          className={cn(
            "absolute -bottom-0.5 -right-0.5 size-2.5 rounded-full border-2 border-surface",
            online ? "bg-success" : "bg-fg-subtle",
          )}
        />
      ) : null}
    </span>
  );
}

function DeviceGlyph({ kind }: { kind: string }) {
  if (kind === "android_tv") {
    return (
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <rect x="2.5" y="5" width="19" height="12" rx="2" />
        <path d="M8 21h8M12 17v4" />
      </svg>
    );
  }
  if (kind === "android_tablet" || kind === "windows_pc") {
    return (
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <rect x="4" y="2.5" width="16" height="19" rx="2.5" />
        <path d="M10 18.5h4" />
      </svg>
    );
  }
  if (kind === "other_mirrora") {
    return (
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <path d="M12 3 4 7.5v9L12 21l8-4.5v-9L12 3Z" />
        <path d="m4 7.5 8 4.5 8-4.5M12 12v9" />
      </svg>
    );
  }
  return (
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <rect x="6" y="2.5" width="12" height="19" rx="2.5" />
      <path d="M10.5 18.5h3" />
    </svg>
  );
}
