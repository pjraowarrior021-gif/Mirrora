import { describe, expect, it } from "vitest";
import {
  basename,
  dirname,
  formatBytes,
  formatClock,
  formatDuration,
  formatFingerprint,
  percent,
  shortFingerprint,
} from "./format";

describe("format helpers", () => {
  it("formats byte sizes consistently", () => {
    expect(formatBytes(null)).toBe("—");
    expect(formatBytes(-1)).toBe("—");
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(1024)).toBe("1.0 KB");
    expect(formatBytes(1536)).toBe("1.5 KB");
    expect(formatBytes(1024 * 1024)).toBe("1.0 MB");
  });

  it("formats durations and clocks", () => {
    expect(formatDuration(-5)).toBe("—");
    expect(formatDuration(9000)).toBe("9s");
    expect(formatDuration(65_000)).toBe("1m 5s");
    expect(formatDuration(3_665_000)).toBe("1h 1m");
    expect(formatClock(125)).toBe("2:05");
  });

  it("formats and shortens fingerprints", () => {
    const raw = "aabbccdd11223344556677889900eeff";
    expect(formatFingerprint(raw)).toBe("AABB:CCDD:1122:3344:5566:7788:9900:EEFF");
    expect(shortFingerprint(raw)).toBe("AABB:CCDD:…:9900:EEFF");
    expect(shortFingerprint("AABB:CCDD")).toBe("AABB:CCDD");
  });

  it("computes percentages safely", () => {
    expect(percent(0, 0)).toBe(0);
    expect(percent(5, 10)).toBe(50);
    expect(percent(25, 10)).toBe(100);
    expect(percent(-5, 10)).toBe(0);
  });

  it("extracts basename and dirname on Windows and POSIX paths", () => {
    expect(basename("C:\\Users\\PJ\\file.txt")).toBe("file.txt");
    expect(basename("/home/user/doc.pdf")).toBe("doc.pdf");
    expect(dirname("C:\\Users\\PJ\\file.txt")).toBe("C:\\Users\\PJ");
    expect(dirname("/home/user/doc.pdf")).toBe("/home/user");
  });
});
