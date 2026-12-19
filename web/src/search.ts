import type { SearchResult } from "./api/types";
import { effectiveBitrate, extensionOf, fileName, folderOf } from "./format";

// The same rows, sorting and filters as the desktop app
// (crates/slsk-gui/src/model/search.rs).

export type SortKey = "file" | "size" | "quality" | "user" | "slot" | "queue" | "speed";

export interface Sort {
  key: SortKey;
  descending: boolean;
}

export interface Filters {
  minBitrate: string;
  minSize: string;
  maxSize: string;
  types: string;
  freeSlotOnly: boolean;
}

export const NO_FILTERS: Filters = { minBitrate: "", minSize: "", maxSize: "", types: "", freeSlotOnly: false };
const MEGABYTE = 1024 * 1024;

export const COLUMNS: { key: SortKey; label: string }[] = [
  { key: "size", label: "Size" },
  { key: "quality", label: "Quality" },
  { key: "user", label: "User" },
  { key: "slot", label: "Slot" },
  { key: "queue", label: "Queue" },
  { key: "speed", label: "Speed" },
];

export type Row =
  | { kind: "user"; username: string; files: number; slotFree: boolean; speed: number; queue: number }
  | { kind: "folder"; username: string; folder: string; files: number }
  | { kind: "file"; result: SearchResult };

function number(text: string): number | null {
  const trimmed = text.trim();
  return /^\d+$/.test(trimmed) ? Number(trimmed) : null;
}

export function parseExtensions(text: string): string[] {
  return text
    .split(/[\s,]+/)
    .map((part) => part.replace(/^\./, "").toLowerCase())
    .filter(Boolean);
}

export function matches(result: SearchResult, filters: Filters): boolean {
  if (filters.freeSlotOnly && !result.slot_free) return false;
  const size = result.file.size;
  const minSize = number(filters.minSize);
  const maxSize = number(filters.maxSize);
  if (minSize !== null && size < minSize * MEGABYTE) return false;
  if (maxSize !== null && size > maxSize * MEGABYTE) return false;
  const minBitrate = number(filters.minBitrate);
  if (minBitrate !== null) {
    const attributes = result.file.attributes;
    const lossless = attributes.sample_rate !== null || attributes.bit_depth !== null;
    if (attributes.bitrate !== null ? attributes.bitrate < minBitrate : !lossless) return false;
  }
  const types = parseExtensions(filters.types);
  return types.length === 0 || types.includes(extensionOf(result.file.path));
}

function compare(a: SearchResult, b: SearchResult, key: SortKey): number {
  switch (key) {
    case "file":
      return fileName(a.file.path).toLowerCase().localeCompare(fileName(b.file.path).toLowerCase());
    case "size":
      return a.file.size - b.file.size;
    case "quality":
      return effectiveBitrate(a.file.attributes) - effectiveBitrate(b.file.attributes);
    case "user":
      return a.username.toLowerCase().localeCompare(b.username.toLowerCase());
    case "slot":
      return Number(a.slot_free) - Number(b.slot_free);
    case "queue":
      return a.queue_length - b.queue_length;
    case "speed":
      return a.avg_speed - b.avg_speed;
  }
}

/** Users and folders follow the order of their first file after sorting. */
export function resultRows(results: SearchResult[], filters: Filters, sort: Sort): Row[] {
  const order = results.filter((result) => matches(result, filters));
  order.sort((a, b) => (sort.descending ? -1 : 1) * compare(a, b, sort.key));
  const users = new Map<string, { first: SearchResult; folders: Map<string, SearchResult[]> }>();
  for (const result of order) {
    let group = users.get(result.username);
    if (!group) {
      group = { first: result, folders: new Map() };
      users.set(result.username, group);
    }
    const folder = folderOf(result.file.path);
    const files = group.folders.get(folder);
    if (files) files.push(result);
    else group.folders.set(folder, [result]);
  }
  const rows: Row[] = [];
  for (const [username, group] of users) {
    rows.push({
      kind: "user",
      username,
      files: [...group.folders.values()].reduce((sum, files) => sum + files.length, 0),
      slotFree: group.first.slot_free,
      speed: group.first.avg_speed,
      queue: group.first.queue_length,
    });
    for (const [folder, files] of group.folders) {
      rows.push({ kind: "folder", username, folder, files: files.length });
      for (const result of files) rows.push({ kind: "file", result });
    }
  }
  return rows;
}

