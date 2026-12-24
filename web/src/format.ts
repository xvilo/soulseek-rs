import type { ConnectionState, FileAttributes, PortCheck, PortStatus, RemoteFile, TransferState } from "./api/types";

// The same words and units as the desktop app (crates/slsk-gui/src/model).

const UNITS = ["KB", "MB", "GB", "TB"];

export function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  let value = bytes / 1024;
  let unit = 0;
  while (value >= 1024 && unit < UNITS.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value.toFixed(1)} ${UNITS[unit]}`;
}

/** "19.3 of 36.2 MB": both amounts in the unit of the total. */
export function formatSizeOf(done: number, total: number): string {
  if (total < 1024) return `${done} of ${total} B`;
  let divisor = 1024;
  let unit = 0;
  while (total / divisor >= 1024 && unit < UNITS.length - 1) {
    divisor *= 1024;
    unit += 1;
  }
  return `${(done / divisor).toFixed(1)} of ${(total / divisor).toFixed(1)} ${UNITS[unit]}`;
}

export function formatSpeed(bytesPerSec: number): string {
  return `${formatSize(bytesPerSec)}/s`;
}

export function formatDuration(seconds: number | null): string {
  if (seconds === null) return "";
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  const secs = String(seconds % 60).padStart(2, "0");
  return hours > 0 ? `${hours}:${String(minutes).padStart(2, "0")}:${secs}` : `${minutes}:${secs}`;
}

export function formatTime(millis: number): string {
  return new Date(millis).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false });
}

export function formatDateTime(millis: number): string {
  return new Date(millis).toLocaleString([], { dateStyle: "medium", timeStyle: "short" });
}

export function fileName(path: string): string {
  return path.slice(path.lastIndexOf("\\") + 1);
}

export function folderOf(path: string): string {
  const cut = path.lastIndexOf("\\");
  return cut < 0 ? "" : path.slice(0, cut);
}

export function extensionOf(path: string): string {
  const name = fileName(path);
  const dot = name.lastIndexOf(".");
  return dot < 0 ? "" : name.slice(dot + 1).toLowerCase();
}

export type QualityTier = "lossless" | "high" | "low" | "unknown";

const LOSSLESS = ["flac", "alac", "ape", "wav", "aiff", "aif", "wv"];

/** Mirrors `RemoteFile::quality_tier` in slsk-core. */
export function qualityTier(file: RemoteFile): QualityTier {
  const attributes = file.attributes;
  if (
    LOSSLESS.includes(extensionOf(file.path)) ||
    attributes.bit_depth !== null ||
    (attributes.bitrate === null && attributes.sample_rate !== null)
  ) {
    return "lossless";
  }
  if (attributes.bitrate === null) return "unknown";
  // V0 averages about 245 kbps, so it counts with 256 and 320.
  return attributes.bitrate >= 220 ? "high" : "low";
}

/** The format, then bit depth and sample rate or the bitrate. */
export function qualityChip(file: RemoteFile): string {
  const extension = extensionOf(file.path).toUpperCase();
  const attributes = file.attributes;
  let detail: string | null = null;
  switch (qualityTier(file)) {
    case "lossless":
      if (attributes.sample_rate !== null) {
        const rate = attributes.sample_rate / 1000;
        detail = attributes.bit_depth !== null ? `${attributes.bit_depth}/${rate}` : `${rate}`;
      }
      break;
    case "high":
    case "low": {
      const bitrate = attributes.bitrate ?? 0;
      if (attributes.vbr === true) detail = bitrate >= 220 ? "V0" : bitrate >= 170 ? "V2" : `VBR ${bitrate}`;
      else detail = String(bitrate);
      break;
    }
    case "unknown":
      break;
  }
  if (detail === null) return extension;
  return extension ? `${extension} ${detail}` : detail;
}

/** Lossless files rarely report a bitrate; theirs is estimated for sorting. */
export function effectiveBitrate(attributes: FileAttributes): number {
  if (attributes.bitrate !== null) return attributes.bitrate;
  return ((attributes.sample_rate ?? 0) * (attributes.bit_depth ?? 16) * 2) / 1000;
}

export type Tone = "normal" | "active" | "success" | "warning" | "danger";

export function connectionText(connection: ConnectionState): string {
  switch (connection.type) {
    case "Disconnected":
      return connection.data.reason ? `Offline: ${connection.data.reason}` : "Offline";
    case "Connecting":
      return "Connecting…";
    case "LoggedIn":
      return `Online as ${connection.data.username}`;
    case "Reconnecting":
      return `Reconnecting in ${connection.data.retry_in_secs} s: ${connection.data.reason}`;
  }
}

export function connectionTone(connection: ConnectionState): Tone {
  switch (connection.type) {
    case "Disconnected":
      return connection.data.reason ? "danger" : "normal";
    case "Connecting":
    case "Reconnecting":
      return "warning";
    case "LoggedIn":
      return "success";
  }
}

/** A check from the internet says more than the router's word, so its
 * outcome goes first. */
export function portText(port: PortStatus, check: PortCheck | null): string {
  switch (check?.type) {
    case "Checking":
      return "Port: checking";
    case "Open":
      return `Port ${check.data.port} open`;
    case "Closed":
      return `Port ${check.data.port} closed`;
  }
  switch (port.type) {
    case "Unknown":
      return "Port: checking";
    case "Mapped":
      return `Port ${port.data.external_port} open`;
    case "Unmapped":
      return "Port not confirmed";
    case "Failed":
      return `Port closed: ${port.data.reason}`;
  }
}

export function portReport(port: PortStatus, check: PortCheck): { tone: Tone; headline: string; detail: string } {
  switch (check.type) {
    case "Checking":
      return { tone: "normal", headline: "Checking the port…", detail: "Asking Soulseek's website to connect to you" };
    case "Open":
      return {
        tone: "success",
        headline: `Port ${check.data.port} is open`,
        detail: `Checked from the internet at ${formatTime(check.data.checked_at)}`,
      };
    case "Closed": {
      const checked = `Checked from the internet at ${formatTime(check.data.checked_at)}`;
      return {
        tone: "danger",
        headline: `Port ${check.data.port} is closed: other users can't connect to you`,
        detail: port.type === "Failed" ? `${port.data.reason}. ${checked}` : checked,
      };
    }
    case "Failed":
      return { tone: "warning", headline: "Couldn't check the port", detail: check.data.reason };
  }
}

export function transferStateText(state: TransferState): string {
  switch (state.type) {
    case "Queued":
      return state.data.place === null ? "Queued" : `Queued (#${state.data.place})`;
    case "Connecting":
      return "Connecting";
    case "InProgress":
      return formatSpeed(state.data.bytes_per_sec);
    case "Paused":
      return "Paused";
    case "Completed":
      return "Finished";
    case "Failed":
      return `Failed: ${state.data.reason}`;
  }
}

export function transferTone(state: TransferState): Tone {
  switch (state.type) {
    case "Queued":
      return "warning";
    case "Connecting":
    case "Paused":
      return "normal";
    case "InProgress":
      return "active";
    case "Completed":
      return "success";
    case "Failed":
      return "danger";
  }
}
