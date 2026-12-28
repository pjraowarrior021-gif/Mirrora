import { describe, expect, it } from "vitest";

function buildUniversalPairingUrl(rawUri: string): string {
  return `https://pjraowarrior021-gif.github.io/mirrora/#pair?u=${encodeURIComponent(rawUri)}`;
}

function unwrapPairingUri(raw: string): string {
  const trimmed = raw.trim();
  const idx = trimmed.indexOf("#");
  if (idx >= 0 && idx + 1 < trimmed.length) {
    const fragment = trimmed.slice(idx + 1);
    if (fragment.toLowerCase().startsWith("mirrora://pair")) return fragment;
    if (fragment.toLowerCase().startsWith("pair?")) {
      const params = new URLSearchParams(fragment.slice(5));
      const inner = params.get("u")?.trim() ?? "";
      if (inner.toLowerCase().startsWith("mirrora://pair")) return inner;
    }
  }
  return trimmed;
}

describe("MIRRORA Link QR universal wrapper", () => {
  it("round-trips the exact mirrora://pair URI through #pair?u=", () => {
    const fp = "ab".repeat(32);
    const raw = `mirrora://pair?v=1&host=192.168.0.105&port=45823&code=123456&token=abcDEF_-123&fp=${fp}&device_id=pc-1&name=PJ%27s+Laptop`;
    const wrapped = buildUniversalPairingUrl(raw);
    expect(wrapped.startsWith("https://pjraowarrior021-gif.github.io/mirrora/#pair?u=")).toBe(true);
    expect(unwrapPairingUri(wrapped)).toBe(raw);
  });

  it("handles direct mirrora://pair URIs and rejects ADB WIFI QR codes", () => {
    const raw = "mirrora://pair?v=1&host=127.0.0.1&port=45823&code=000001";
    expect(unwrapPairingUri(raw)).toBe(raw);
    const adb = "WIFI:T:ADB;S:studio-abc;P:secret;;";
    expect(unwrapPairingUri(adb)).toBe(adb);
    expect(unwrapPairingUri(adb).startsWith("mirrora://pair")).toBe(false);
  });
});
