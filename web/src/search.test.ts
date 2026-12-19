import { expect, test } from "vitest";
import type { SearchResult } from "./api/types";
import { type Filters, NO_FILTERS, matches, parseExtensions, resultRows, type Row } from "./search";

// The same cases as crates/slsk-gui/src/model/search.rs.

const MEGABYTE = 1024 * 1024;

function result(username: string, path: string, size: number, bitrate: number | null): SearchResult {
  return {
    username,
    file: { path, size, attributes: { bitrate, duration_secs: null, vbr: null, sample_rate: null, bit_depth: null } },
    slot_free: true,
    avg_speed: 100,
    queue_length: 0,
  };
}

const filters = (partial: Partial<Filters>): Filters => ({ ...NO_FILTERS, ...partial });

function summary(rows: Row[], results: SearchResult[]): string[] {
  return rows.map((row) => {
    switch (row.kind) {
      case "user":
        return `user ${row.username} ${row.files}`;
      case "folder":
        return `folder ${row.folder} ${row.files}`;
      case "file":
        return `file ${results.indexOf(row.result)}`;
    }
  });
}

test("extensions are normalised", () => {
  expect(parseExtensions(" flac, .MP3  ogg,")).toEqual(["flac", "mp3", "ogg"]);
  expect(parseExtensions("  ")).toEqual([]);
});

test("numbers in the filter boxes must be whole numbers", () => {
  const mp3 = result("a", "Music\\song.mp3", 5 * MEGABYTE, 192);
  expect(matches(mp3, filters({ minSize: " 6 " }))).toBe(false);
  expect(matches(mp3, filters({ minSize: "6abc" }))).toBe(true);
});

test("filters check bitrate, size, extension and slot", () => {
  const mp3 = result("a", "Music\\song.mp3", 5 * MEGABYTE, 192);
  expect(matches(mp3, filters({ minBitrate: "256" }))).toBe(false);
  expect(matches(mp3, filters({ minSize: "6" }))).toBe(false);
  expect(matches(mp3, filters({ maxSize: "4" }))).toBe(false);
  expect(matches(mp3, filters({ types: "flac" }))).toBe(false);
  expect(matches(mp3, filters({ types: "mp3" }))).toBe(true);
  const busy = { ...mp3, slot_free: false };
  expect(matches(busy, filters({ freeSlotOnly: true }))).toBe(false);
  expect(matches(mp3, filters({ freeSlotOnly: true }))).toBe(true);
});

test("lossless files without a bitrate pass the bitrate filter", () => {
  const flac = result("a", "Music\\song.flac", 1, null);
  flac.file.attributes.sample_rate = 44_100;
  const unknown = result("a", "Music\\notes.txt", 1, null);
  expect(matches(flac, filters({ minBitrate: "320" }))).toBe(true);
  expect(matches(unknown, filters({ minBitrate: "320" }))).toBe(false);
});

test("rows group by user, then folder", () => {
  const results = [
    result("bob", "Music\\A\\1.mp3", 1, null),
    result("amy", "Share\\X\\1.mp3", 1, null),
    result("bob", "Music\\B\\2.mp3", 1, null),
    result("bob", "Music\\A\\3.mp3", 1, null),
  ];
  const rows = resultRows(results, NO_FILTERS, { key: "file", descending: false });
  expect(summary(rows, results)).toEqual([
    "user bob 3",
    "folder Music\\A 2",
    "file 0",
    "file 3",
    "folder Music\\B 1",
    "file 2",
    "user amy 1",
    "folder Share\\X 1",
    "file 1",
  ]);
});

test("sorting orders files and groups", () => {
  const results = [
    result("small", "M\\a.mp3", 10, null),
    result("big", "M\\b.mp3", 30, null),
    result("small", "M\\c.mp3", 20, null),
  ];
  const rows = resultRows(results, NO_FILTERS, { key: "size", descending: true });
  expect(summary(rows, results).filter((line) => line.startsWith("file"))).toEqual(["file 1", "file 2", "file 0"]);
  expect(rows[0]).toMatchObject({ kind: "user", username: "big" });
});

test("filtered-out files leave no empty groups", () => {
  const results = [result("bob", "M\\a.mp3", 10, null)];
  expect(resultRows(results, filters({ minSize: "1" }), { key: "speed", descending: true })).toEqual([]);
});
