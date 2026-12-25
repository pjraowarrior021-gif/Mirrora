import { Select } from "@/components/ui/primitives";
import { deviceKindLabel } from "@/lib/constants";
import type { Device } from "@/lib/types";
import { cn } from "@/lib/cn";

/**
 * Native select over the live device list. Shows the real status of each device so no page
 * ever presents an offline or untrusted device as if it were ready.
 */
export function DeviceSelect({
  devices,
  value,
  onChange,
  placeholder = "Select a device…",
  className,
  id,
  disabled,
  emptyLabel = "No devices",
  allowAll = false,
  allLabel = "All devices",
}: {
  devices: Device[];
  value: string;
  onChange: (id: string) => void;
  placeholder?: string;
  className?: string;
  id?: string;
  disabled?: boolean;
  emptyLabel?: string;
  allowAll?: boolean;
  allLabel?: string;
}) {
  return (
    <Select
      id={id}
      value={value}
      disabled={disabled || (devices.length === 0 && !allowAll)}
      onChange={(e) => onChange(e.target.value)}
      className={cn(className)}
    >
      {allowAll ? <option value="">{allLabel}</option> : <option value="">{devices.length === 0 ? emptyLabel : placeholder}</option>}
      {devices.map((d) => {
        const status = d.online
          ? "online"
          : d.status === "unauthorized"
            ? "unauthorized"
            : "offline";
        const trust = d.trust === "trusted" ? "" : ` · ${d.trust}`;
        return (
          <option key={d.id} value={d.id}>
            {d.alias || d.name} — {deviceKindLabel(d.kind)} · {status}
            {trust}
          </option>
        );
      })}
    </Select>
  );
}

export function deviceLabel(d: Device): string {
  return d.alias || d.name;
}
