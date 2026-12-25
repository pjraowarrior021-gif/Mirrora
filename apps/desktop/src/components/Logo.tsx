import { useId } from "react";
import { cn } from "@/lib/cn";

/** MIRRORA mark: a rounded tile with two linked nodes and an orbital arc. */
export function Logo({ className, size = 22 }: { className?: string; size?: number }) {
  const id = useId().replace(/[:]/g, "");
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 32 32"
      fill="none"
      aria-hidden="true"
      className={cn("shrink-0", className)}
    >
      <defs>
        <linearGradient id={`${id}-bg`} x1="3" y1="2" x2="29" y2="30" gradientUnits="userSpaceOnUse">
          <stop stopColor="#8f72ff" />
          <stop offset="0.55" stopColor="#6a48ff" />
          <stop offset="1" stopColor="#3f7dff" />
        </linearGradient>
        <linearGradient id={`${id}-sheen`} x1="16" y1="0" x2="16" y2="16" gradientUnits="userSpaceOnUse">
          <stop stopColor="#ffffff" stopOpacity="0.35" />
          <stop offset="1" stopColor="#ffffff" stopOpacity="0" />
        </linearGradient>
      </defs>
      <rect x="1" y="1" width="30" height="30" rx="9" fill={`url(#${id}-bg)`} />
      <rect x="1" y="1" width="30" height="30" rx="9" fill={`url(#${id}-sheen)`} />
      <path
        d="M9.5 22V11.5l6.5 6 6.5-6V22"
        stroke="#ffffff"
        strokeWidth="2.5"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
      <circle cx="9.5" cy="10.5" r="2.3" fill="#ffffff" />
      <circle cx="22.5" cy="10.5" r="2.3" fill="#ffffff" />
      <circle cx="16" cy="18.6" r="1.6" fill="#ffffff" fillOpacity="0.9" />
    </svg>
  );
}

export function LogoWordmark({ className }: { className?: string }) {
  return (
    <span className={cn("flex items-center gap-2", className)}>
      <Logo size={20} />
      <span className="text-[13px] font-extrabold tracking-[0.18em] text-fg">MIRRORA</span>
    </span>
  );
}
