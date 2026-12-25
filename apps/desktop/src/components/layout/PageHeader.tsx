import * as React from "react";
import type { LucideIcon } from "lucide-react";
import { cn } from "@/lib/cn";

export function PageHeader({
  icon: Icon,
  title,
  description,
  actions,
  eyebrow,
  className,
}: {
  icon?: LucideIcon;
  title: string;
  description?: string;
  actions?: React.ReactNode;
  eyebrow?: React.ReactNode;
  className?: string;
}) {
  return (
    <header className={cn("flex flex-wrap items-start justify-between gap-4", className)}>
      <div className="flex min-w-0 items-start gap-3.5">
        {Icon ? (
          <span className="orbit-border mt-0.5 grid size-11 shrink-0 place-items-center rounded-2xl border border-line bg-surface text-primary-strong shadow-soft">
            <Icon className="size-[21px]" />
          </span>
        ) : null}
        <div className="min-w-0">
          {eyebrow ? (
            <div className="mb-1 flex items-center gap-2 text-[11px] font-bold uppercase tracking-[0.14em] text-fg-subtle">
              {eyebrow}
            </div>
          ) : null}
          <h1 className="text-[26px] font-extrabold leading-tight tracking-[-0.03em] text-fg">{title}</h1>
          {description ? (
            <p className="mt-1 max-w-2xl text-[13px] leading-relaxed text-fg-muted">{description}</p>
          ) : null}
        </div>
      </div>
      {actions ? <div className="flex flex-wrap items-center gap-2">{actions}</div> : null}
    </header>
  );
}

export function PageBody({
  children,
  className,
}: {
  children: React.ReactNode;
  className?: string;
}) {
  return <div className={cn("flex flex-col gap-5", className)}>{children}</div>;
}
