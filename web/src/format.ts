import type { ConnectionState, FileAttributes, PortStatus, TransferState } from "./api/types";

const UNITS = ["B", "KB", "MB", "GB", "TB"];

export function formatSize(bytes: number): string {
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < UNITS.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value >= 10 || unit === 0 ? value.toFixed(0) : value.toFixed(1)} ${UNITS[unit]}`;
}

export function formatSpeed(bytesPerSec: number): string {
  return `${formatSize(bytesPerSec)}/s`;
}

export function formatDuration(seconds: number | null): string {
  if (seconds === null) return "";
  const minutes = Math.floor(seconds / 60);
  return `${minutes}:${String(seconds % 60).padStart(2, "0")}`;
}

export function formatBitrate(attributes: FileAttributes): string {
  if (attributes.bitrate !== null) return `${attributes.bitrate}${attributes.vbr ? " vbr" : ""}`;
  if (attributes.bit_depth !== null && attributes.sample_rate !== null) {
    return `${attributes.bit_depth}/${attributes.sample_rate / 1000}`;
  }
  return "";
}

export function formatTime(millis: number): string {
  return new Date(millis).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

export function fileName(path: string): string {
  return path.slice(path.lastIndexOf("\\") + 1);
}

export function folderOf(path: string): string {
  const cut = path.lastIndexOf("\\");
  return cut < 0 ? "" : path.slice(0, cut);
}

export function connectionText(connection: ConnectionState): string {
  switch (connection.type) {
    case "Disconnected":
      return connection.data.reason ? `Offline: ${connection.data.reason}` : "Offline";
    case "Connecting":
      return "Connecting…";
    case "LoggedIn":
      return `Online as ${connection.data.username}`;
    case "Reconnecting":
      return `Reconnecting in ${connection.data.retry_in_secs}s: ${connection.data.reason}`;
  }
}

export function portText(port: PortStatus): string {
  switch (port.type) {
    case "Unknown":
      return "Port: checking";
    case "Mapped":
      return `Port ${port.data.external_port} forwarded`;
    case "Unmapped":
      return "Port listening, not forwarded";
    case "Failed":
      return `Port failed: ${port.data.reason}`;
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
      return "Done";
    case "Failed":
      return `Failed: ${state.data.reason}`;
  }
}
