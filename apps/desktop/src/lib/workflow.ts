import type { Action, Condition, Device, ScrcpyProfile, Trigger, Workflow } from "./types";
import { WORKFLOW_PAGES } from "./constants";

export const MAX_WORKFLOW_NAME = 80;
export const MAX_WORKFLOW_ACTIONS = 12;
export const MAX_WORKFLOW_CONDITIONS = 12;

export function blankWorkflow(): Workflow {
  return {
    id: "",
    name: "",
    description: "",
    enabled: false,
    trigger: { type: "manual" },
    conditions: [],
    actions: [{ type: "notify", title: "MIRRORA", message: "Workflow ran." }],
    createdAt: 0,
    updatedAt: 0,
  };
}

export const TRIGGER_TYPES: { type: Trigger["type"]; label: string; description: string }[] = [
  { type: "manual", label: "Manual", description: "Only runs when you start it from Automation Studio." },
  { type: "device_connected", label: "Device connected", description: "Fires when an ADB device comes online." },
  { type: "trusted_device_connected", label: "Trusted device connected", description: "Fires when a trusted device comes online." },
  { type: "clipboard_received", label: "Clipboard received", description: "Fires when a paired device sends clipboard text." },
  { type: "transfer_completed", label: "Transfer completed", description: "Fires when a file transfer finishes and verifies." },
];

export const CONDITION_TYPES: { type: Condition["type"]; label: string }[] = [
  { type: "device_trusted", label: "Device is trusted" },
  { type: "device_online", label: "Device is online" },
  { type: "device_android", label: "Device is Android" },
  { type: "permission_granted", label: "Permission granted" },
  { type: "device_is_kind", label: "Device is kind" },
];

export const ACTION_TYPES: { type: Action["type"]; label: string; description: string }[] = [
  { type: "notify", label: "Show notification", description: "Post an in-app toast with a title and message." },
  { type: "open_page", label: "Open page", description: "Navigate MIRRORA to a specific page." },
  { type: "apply_profile", label: "Apply mirror profile", description: "Set the default scrcpy profile." },
  { type: "start_mirror", label: "Start mirror", description: "Launch a supervised mirror session." },
  { type: "stop_mirror", label: "Stop mirror", description: "Stop active mirror sessions." },
  { type: "enable_clipboard_sync", label: "Enable clipboard sync", description: "Turn on clipboard sync for a device." },
  { type: "disable_clipboard_sync", label: "Disable clipboard sync", description: "Turn off clipboard sync for a device." },
];

export const DEVICE_KIND_OPTIONS = [
  { value: "android_phone", label: "Android phone" },
  { value: "android_tablet", label: "Android tablet" },
  { value: "android_tv", label: "Android TV" },
  { value: "windows_pc", label: "Windows PC" },
  { value: "other_mirrora", label: "MIRRORA peer" },
  { value: "unknown", label: "Unknown" },
];

export const PERMISSION_OPTIONS = [
  { value: "screen_view", label: "Screen viewing" },
  { value: "remote_input", label: "Remote input" },
  { value: "file_access", label: "File access" },
  { value: "clipboard", label: "Clipboard" },
  { value: "audio", label: "Audio" },
  { value: "camera", label: "Camera" },
  { value: "notifications", label: "Notifications" },
  { value: "persistent_session", label: "Persistent session" },
];

export function triggerLabel(trigger: Trigger): string {
  switch (trigger.type) {
    case "manual":
      return "Manual";
    case "device_connected":
      return "Device connected";
    case "trusted_device_connected":
      return "Trusted device connected";
    case "clipboard_received":
      return "Clipboard received";
    case "transfer_completed":
      return "Transfer completed";
    default:
      return "Unknown trigger";
  }
}

function deviceName(devices: Device[], id: string | null | undefined): string | null {
  if (!id) return null;
  const d = devices.find((x) => x.id === id);
  return d ? d.alias || d.name : id;
}

function pageName(page: string): string {
  return WORKFLOW_PAGES.find((p) => p.id === page)?.label ?? page;
}

export function conditionLabel(c: Condition): string {
  switch (c.type) {
    case "device_trusted":
      return "Device is trusted";
    case "device_online":
      return "Device is online";
    case "device_android":
      return "Device is Android";
    case "permission_granted":
      return `Permission granted: ${PERMISSION_OPTIONS.find((p) => p.value === c.permission)?.label ?? c.permission}`;
    case "device_is_kind":
      return `Device kind is ${DEVICE_KIND_OPTIONS.find((k) => k.value === c.kind)?.label ?? c.kind}`;
    default:
      return "Unknown condition";
  }
}

export function actionLabel(
  a: Action,
  devices: Device[] = [],
  profiles: ScrcpyProfile[] = [],
): string {
  const dev = (id: string | null | undefined) => {
    const n = deviceName(devices, id);
    return n ? ` on ${n}` : " on the triggering device";
  };
  const prof = (id: string | null | undefined) =>
    id ? (profiles.find((p) => p.id === id)?.name ?? id) : "default profile";
  switch (a.type) {
    case "notify":
      return `Notify “${a.title || "Untitled"}”`;
    case "open_page":
      return `Open ${pageName(a.page)}`;
    case "apply_profile":
      return `Apply profile ${prof(a.profileId)}${dev(a.deviceId)}`;
    case "start_mirror":
      return `Start mirror with ${prof(a.profileId ?? null)}${dev(a.deviceId)}`;
    case "stop_mirror":
      return `Stop mirror${dev(a.deviceId)}`;
    case "enable_clipboard_sync":
      return `Enable clipboard sync${dev(a.deviceId)}`;
    case "disable_clipboard_sync":
      return `Disable clipboard sync${dev(a.deviceId)}`;
    default:
      return "Unknown action";
  }
}

export interface WorkflowValidation {
  ok: boolean;
  errors: string[];
}

/** Client-side validation mirroring the guards in `mirrora-automation`. The backend still validates. */
export function validateWorkflow(wf: Workflow): WorkflowValidation {
  const errors: string[] = [];
  const name = wf.name.trim();
  if (!name) errors.push("Give the workflow a name.");
  if (name.length > MAX_WORKFLOW_NAME) errors.push(`Keep the name under ${MAX_WORKFLOW_NAME} characters.`);
  if (wf.description.length > 400) errors.push("Keep the description under 400 characters.");
  if (wf.actions.length === 0) errors.push("Add at least one action.");
  if (wf.actions.length > MAX_WORKFLOW_ACTIONS) errors.push(`Use at most ${MAX_WORKFLOW_ACTIONS} actions.`);
  if (wf.conditions.length > MAX_WORKFLOW_CONDITIONS) errors.push(`Use at most ${MAX_WORKFLOW_CONDITIONS} conditions.`);

  wf.actions.forEach((a, i) => {
    const n = i + 1;
    switch (a.type) {
      case "open_page":
        if (!WORKFLOW_PAGES.some((p) => p.id === a.page)) errors.push(`Action ${n}: choose a valid page.`);
        break;
      case "notify":
        if (!a.title.trim()) errors.push(`Action ${n}: add a notification title.`);
        if (a.title.length > 80) errors.push(`Action ${n}: notification title is too long.`);
        if (!a.message.trim()) errors.push(`Action ${n}: add a notification message.`);
        if (a.message.length > 240) errors.push(`Action ${n}: notification message is too long.`);
        break;
      case "apply_profile":
        if (!a.profileId.trim()) errors.push(`Action ${n}: choose a profile.`);
        break;
      default:
        break;
    }
  });

  for (const c of wf.conditions) {
    if (c.type === "permission_granted" && !c.permission) errors.push("A permission condition needs a permission.");
    if (c.type === "device_is_kind" && !c.kind) errors.push("A device kind condition needs a kind.");
  }

  if (wf.trigger.type !== "manual" && wf.enabled === false) {
    // Not an error: saving a disabled workflow is fine. Included here to document intent.
  }

  return { ok: errors.length === 0, errors };
}

/** Trim and normalise free-text fields before sending a workflow to the backend. */
export function normalizeWorkflow(wf: Workflow): Workflow {
  return {
    ...wf,
    name: wf.name.trim(),
    description: wf.description.trim(),
    actions: wf.actions.map((a) => {
      if (a.type === "notify") return { ...a, title: a.title.trim(), message: a.message.trim() };
      return a;
    }),
  };
}

export function workflowSummary(wf: Workflow, devices: Device[] = [], profiles: ScrcpyProfile[] = []): string {
  const trigger = triggerLabel(wf.trigger);
  const first = wf.actions[0];
  const tail = wf.actions.length > 1 ? ` +${wf.actions.length - 1} more` : "";
  return `${trigger} → ${first ? actionLabel(first, devices, profiles) : "no actions"}${tail}`;
}

export function newAction(type: Action["type"], defaultProfileId?: string): Action {
  switch (type) {
    case "notify":
      return { type: "notify", title: "MIRRORA", message: "" };
    case "open_page":
      return { type: "open_page", page: "overview" };
    case "apply_profile":
      return { type: "apply_profile", profileId: defaultProfileId ?? "", deviceId: null };
    case "start_mirror":
      return { type: "start_mirror", profileId: defaultProfileId ?? null, deviceId: null };
    case "stop_mirror":
      return { type: "stop_mirror", deviceId: null };
    case "enable_clipboard_sync":
      return { type: "enable_clipboard_sync", deviceId: null };
    case "disable_clipboard_sync":
      return { type: "disable_clipboard_sync", deviceId: null };
    default:
      return { type: "notify", title: "MIRRORA", message: "" };
  }
}
