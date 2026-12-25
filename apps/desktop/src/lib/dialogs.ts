import { open, save } from "@tauri-apps/plugin-dialog";
import { isTauri } from "./api";

export async function pickFile(title: string, filters?: { name: string; extensions: string[] }[]): Promise<string | null> {
  if (!isTauri()) return null;
  try {
    const res = await open({ title, multiple: false, directory: false, filters });
    return typeof res === "string" ? res : null;
  } catch {
    return null;
  }
}

export async function pickFiles(title: string, filters?: { name: string; extensions: string[] }[]): Promise<string[]> {
  if (!isTauri()) return [];
  try {
    const res = await open({ title, multiple: true, directory: false, filters });
    if (!res) return [];
    return Array.isArray(res) ? res : [res];
  } catch {
    return [];
  }
}

export async function pickDirectory(title: string): Promise<string | null> {
  if (!isTauri()) return null;
  try {
    const res = await open({ title, multiple: false, directory: true });
    return typeof res === "string" ? res : null;
  } catch {
    return null;
  }
}

export async function pickSavePath(title: string, defaultPath?: string, filters?: { name: string; extensions: string[] }[]): Promise<string | null> {
  if (!isTauri()) return null;
  try {
    const res = await save({ title, defaultPath, filters });
    return typeof res === "string" ? res : null;
  } catch {
    return null;
  }
}
