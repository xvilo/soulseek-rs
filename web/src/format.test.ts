import { describe, expect, test } from "vitest";
import type { FileAttributes, RemoteFile } from "./api/types";
import { formatDuration, formatSize, formatSizeOf, formatSpeed, formatTime, portReport, portText, qualityChip, qualityTier } from "./format";

// The same cases as crates/slsk-gui/src/model/format.rs.

const NONE: FileAttributes = { bitrate: null, duration_secs: null, vbr: null, sample_rate: null, bit_depth: null };
const file = (path: string, attributes: Partial<FileAttributes>): RemoteFile => ({
  path,
  size: 1,
  attributes: { ...NONE, ...attributes },
});
const lossless = (bit_depth: number | null, sample_rate: number | null) => ({ bit_depth, sample_rate });
const lossy = (bitrate: number, vbr: boolean) => ({ bitrate, vbr });

describe("quality chips", () => {
  test.each([
    [file("a.flac", lossless(24, 96_000)), "FLAC 24/96"],
    [file("a.flac", lossless(16, 44_100)), "FLAC 16/44.1"],
    [file("a.flac", lossless(null, 48_000)), "FLAC 48"],
    [file("a.flac", {}), "FLAC"],
    [file("a.mp3", lossy(320, false)), "MP3 320"],
    [file("a.mp3", lossy(245, true)), "MP3 V0"],
    [file("a.mp3", lossy(190, true)), "MP3 V2"],
    [file("a.mp3", lossy(130, true)), "MP3 VBR 130"],
    [file("a.mp3", lossy(128, false)), "MP3 128"],
    [file("noext", lossy(128, false)), "128"],
    [file("a.ogg", {}), "OGG"],
    [file("Music\\Album Vol.2\\cover", lossy(128, false)), "128"],
  ])("%o reads %s", (input, label) => {
    expect(qualityChip(input)).toBe(label);
  });

  test("lossless stands above good lossy, which stands above the rest", () => {
    expect(qualityTier(file("a.flac", lossless(16, 44_100)))).toBe("lossless");
    expect(qualityTier(file("a.mp3", lossy(320, false)))).toBe("high");
    expect(qualityTier(file("a.mp3", lossy(128, false)))).toBe("low");
  });
});

describe("sizes", () => {
  test("use binary units with one decimal", () => {
    expect(formatSize(0)).toBe("0 B");
    expect(formatSize(1023)).toBe("1023 B");
    expect(formatSize(1536)).toBe("1.5 KB");
    expect(formatSize(5 * 1024 * 1024 + 300 * 1024)).toBe("5.3 MB");
    expect(formatSize(3 * 1024 * 1024 * 1024)).toBe("3.0 GB");
  });

  test("partial sizes name the unit once", () => {
    expect(formatSizeOf(20_237_517, 37_958_451)).toBe("19.3 of 36.2 MB");
    expect(formatSizeOf(0, 2048)).toBe("0.0 of 2.0 KB");
    expect(formatSizeOf(10, 500)).toBe("10 of 500 B");
  });

  test("speeds are sizes per second", () => {
    expect(formatSpeed(0)).toBe("0 B/s");
    expect(formatSpeed(2 * 1024 * 1024)).toBe("2.0 MB/s");
  });
});

test("a check from the internet outranks the router", () => {
  const checked_at = 47_100_000;
  const refused = { type: "Failed", data: { reason: "The router did not answer" } } as const;
  const mapped = { type: "Mapped", data: { external_port: 2234 } } as const;
  const closed = { type: "Closed", data: { port: 2234, checked_at } } as const;
  expect(portText({ type: "Unmapped" }, null)).toBe("Port not confirmed");
  expect(portText(refused, { type: "Open", data: { port: 2234, checked_at } })).toBe("Port 2234 open");
  expect(portText(mapped, closed)).toBe("Port 2234 closed");
  expect(portText(mapped, { type: "Failed", data: { reason: "no answer" } })).toBe("Port 2234 open");
  expect(portReport(refused, closed).detail).toBe(
    `The router did not answer. Checked from the internet at ${formatTime(checked_at)}`,
  );
});

test("durations show hours only when needed", () => {
  expect(formatDuration(0)).toBe("0:00");
  expect(formatDuration(187)).toBe("3:07");
  expect(formatDuration(3723)).toBe("1:02:03");
});
