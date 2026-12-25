import { DASHBOARD_WIDGETS, DEFAULT_DASHBOARD_WIDGETS, type DashboardWidgetId } from "./constants";
import type { AppSettings } from "./types";

const KNOWN = new Set<string>(DEFAULT_DASHBOARD_WIDGETS);

/**
 * Widgets to render, in saved order. Unknown ids (from a newer or older build) are ignored and
 * known widgets missing from the saved layout are appended so nothing silently disappears.
 */
export function orderedVisibleWidgets(settings: Pick<AppSettings, "dashboardLayout" | "dashboardHidden">): DashboardWidgetId[] {
  const hidden = new Set(settings.dashboardHidden);
  const seen = new Set<string>();
  const out: DashboardWidgetId[] = [];
  for (const id of settings.dashboardLayout) {
    if (KNOWN.has(id) && !seen.has(id) && !hidden.has(id)) {
      seen.add(id);
      out.push(id as DashboardWidgetId);
    }
  }
  for (const id of DEFAULT_DASHBOARD_WIDGETS) {
    if (!seen.has(id) && !hidden.has(id)) out.push(id);
  }
  return out;
}

/** Move a widget one slot earlier (-1) or later (+1) within the full layout order. */
export function moveWidget(layout: string[], id: string, dir: -1 | 1): string[] {
  const clean = normalizeLayout(layout);
  const idx = clean.indexOf(id);
  if (idx < 0) return clean;
  const target = idx + dir;
  if (target < 0 || target >= clean.length) return clean;
  const next = [...clean];
  [next[idx], next[target]] = [next[target], next[idx]];
  return next;
}

export function normalizeLayout(layout: string[]): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const id of layout) {
    if (KNOWN.has(id) && !seen.has(id)) {
      seen.add(id);
      out.push(id);
    }
  }
  for (const id of DEFAULT_DASHBOARD_WIDGETS) if (!seen.has(id)) out.push(id);
  return out;
}

export function toggleHidden(hidden: string[], id: string): string[] {
  const set = new Set(hidden.filter((h) => KNOWN.has(h)));
  if (set.has(id)) set.delete(id);
  else set.add(id);
  return [...DEFAULT_DASHBOARD_WIDGETS].filter((w) => set.has(w));
}

export function widgetLabel(id: string): string {
  return DASHBOARD_WIDGETS[id as DashboardWidgetId]?.label ?? id;
}

export function widgetHiddenCount(settings: Pick<AppSettings, "dashboardHidden">): number {
  return settings.dashboardHidden.filter((h) => KNOWN.has(h)).length;
}
