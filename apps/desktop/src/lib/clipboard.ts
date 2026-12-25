import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { isTauri } from "./api";

/** Copy plain text to the OS clipboard, preferring the browser API and falling back to Tauri. */
export async function copyText(text: string): Promise<boolean> {
  try {
    if (typeof navigator !== "undefined" && navigator.clipboard && window.isSecureContext) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // Fall through to the Tauri clipboard plugin.
  }
  try {
    if (isTauri()) {
      await writeText(text);
      return true;
    }
  } catch {
    // Reporting failure to the caller is enough; the UI simply won't show "Copied".
  }
  return false;
}

export async function readClipboard(): Promise<string | null> {
  try {
    if (typeof navigator !== "undefined" && navigator.clipboard && window.isSecureContext) {
      return await navigator.clipboard.readText();
    }
  } catch {
    // Fall through to the backend helper (the clipboard page offers "Use last copied text").
  }
  return null;
}
