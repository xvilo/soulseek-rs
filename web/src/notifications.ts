// A copy of `crates/slsk-model/src/alert.rs`, checked against the same
// golden fixture, so the web UI and seekd's pushes agree on what notifies.
import type { Alert, AlertTarget, AppState, ChatLine, Event, Notifications, Transfer, TransferState } from "./api/types";
import { isShown, plainText } from "./message";
import { formatRoute, type Route, type ShellRoute } from "./router";

export const MAX_BODY_CHARS = 200;

export const DEFAULT_NOTIFICATIONS: Notifications = {
  browses: true,
  private_messages: true,
  mentions: true,
  uploads: false,
  downloads: true,
  terminal: "bell",
};

const WORD = /[\p{Alphabetic}\p{N}_]/u;

/** Whether `text` says `username`, ignoring case, with no letter, digit or
 * `_` right before or after it. */
export function mentions(text: string, username: string): boolean {
  const name = Array.from(username.toLowerCase());
  if (name.length === 0) return false;
  const chars = Array.from(text.toLowerCase());
  for (let start = 0; start + name.length <= chars.length; start++) {
    if (!name.every((c, i) => chars[start + i] === c)) continue;
    const before = chars[start - 1];
    const after = chars[start + name.length];
    if ((before === undefined || !WORD.test(before)) && (after === undefined || !WORD.test(after))) return true;
  }
  return false;
}

/** A reply to us counts, a reaction to something we said doesn't. */
function lineMentions(line: ChatLine, own: string): boolean {
  const content = line.content;
  switch (content?.type) {
    case undefined:
      return mentions(line.text, own);
    case "Action":
    case "Text":
      return mentions(content.data, own);
    case "Reply":
      return content.data.to === own || mentions(content.data.text, own);
    default:
      return false;
  }
}

function shorten(text: string): string {
  const chars = Array.from(text);
  return chars.length > MAX_BODY_CHARS ? `${chars.slice(0, MAX_BODY_CHARS).join("")}…` : text;
}

function fileName(path: string): string {
  return path.slice(path.lastIndexOf("\\") + 1);
}

function folderOf(path: string): string {
  const cut = path.lastIndexOf("\\");
  return cut < 0 ? "" : path.slice(0, cut);
}

function isFinished(state: TransferState): boolean {
  return state.type === "Completed" || state.type === "Failed";
}

function ownUsername(state: AppState): string | null {
  return state.connection.type === "LoggedIn" ? state.connection.data.username : null;
}

function browsed(username: string, allowed: boolean, folder: string | null): Alert {
  return allowed
    ? {
        kind: "Browsed",
        title: `${username} is browsing your shares`,
        body: shorten(folder === null ? "They were sent your share list." : `They opened ${folder}.`),
        target: { type: "Browse", data: username },
      }
    : {
        kind: "Browsed",
        title: `${username} tried to browse your shares`,
        body: "Your browse setting or a ban kept your files from them.",
        target: { type: "Browse", data: username },
      };
}

function uploadStarted(state: AppState, transfer: Transfer): Alert | null {
  if (state.transfers[transfer.id] || isFinished(transfer.state)) return null;
  const busy = Object.values(state.transfers).some(
    (other) => other.direction === "Upload" && other.username === transfer.username && !isFinished(other.state),
  );
  if (busy) return null;
  return {
    kind: "UploadStarted",
    title: `${transfer.username} queued files from you`,
    body: shorten(fileName(transfer.file.path)),
    target: { type: "Transfers", data: { uploads: true } },
  };
}

function downloadFinished(state: AppState, transfer: Transfer): Alert | null {
  const before = state.transfers[transfer.id];
  if (!before || isFinished(before.state) || !isFinished(transfer.state)) return null;
  const folder = folderOf(transfer.file.path);
  const siblings = Object.values(state.transfers).filter(
    (other) =>
      other.id !== transfer.id &&
      other.direction === "Download" &&
      other.username === transfer.username &&
      folderOf(other.file.path) === folder,
  );
  if (siblings.some((other) => !isFinished(other.state))) return null;
  const failed =
    siblings.filter((other) => other.state.type === "Failed").length + (transfer.state.type === "Failed" ? 1 : 0);
  const total = siblings.length + 1;
  const user = transfer.username;
  const folderName = folder.slice(folder.lastIndexOf("\\") + 1);
  let body: string;
  if (total === 1 && transfer.state.type === "Failed") {
    body = `${fileName(transfer.file.path)} from ${user}: ${transfer.state.data.reason}`;
  } else if (total === 1) {
    body = `${fileName(transfer.file.path)} from ${user}`;
  } else if (failed === 0) {
    body = `${total} files in ${folderName} from ${user}`;
  } else {
    body = `${failed} of ${total} files in ${folderName} from ${user} failed`;
  }
  return {
    kind: failed === 0 ? "DownloadFinished" : "DownloadFailed",
    title: failed === 0 ? "Download finished" : "Download failed",
    body: shorten(body),
    target: { type: "Transfers", data: { uploads: false } },
  };
}

/** The notification `event` calls for, judged against the state before it. */
export function alertFor(state: AppState, event: Event): Alert | null {
  const wanted = state.settings?.notifications ?? DEFAULT_NOTIFICATIONS;
  switch (event.type) {
    case "SharesBrowsed":
      return wanted.browses ? browsed(event.data.username, event.data.allowed, event.data.folder) : null;
    case "PrivateMessage": {
      const { username, line } = event.data;
      if (!wanted.private_messages || !line.incoming || !isShown(line)) return null;
      return {
        kind: "PrivateMessage",
        title: `Message from ${username}`,
        body: shorten(plainText(line)),
        target: { type: "PrivateChat", data: username },
      };
    }
    case "RoomMessage": {
      const { room, line } = event.data;
      const own = ownUsername(state);
      if (!wanted.mentions || !line.incoming || own === null || !lineMentions(line, own)) return null;
      return {
        kind: "Mention",
        title: `${line.username} mentioned you in ${room}`,
        body: shorten(plainText(line)),
        target: { type: "Room", data: room },
      };
    }
    case "TransferUpdated": {
      const transfer = event.data;
      if (transfer.direction === "Upload") return wanted.uploads ? uploadStarted(state, transfer) : null;
      return wanted.downloads ? downloadFinished(state, transfer) : null;
    }
    default:
      return null;
  }
}

export function targetRoute(target: AlertTarget): ShellRoute {
  switch (target.type) {
    case "PrivateChat":
      return { page: "chat", user: target.data };
    case "Room":
      return { page: "rooms", room: target.data };
    case "Browse":
      return { page: "browse", user: target.data, folder: null };
    case "Transfers":
      return { page: "transfers", uploads: target.data.uploads, filter: "all" };
  }
}

export function targetUrl(target: AlertTarget): string {
  return formatRoute(targetRoute(target));
}

/** Whether `route` already shows what the alert is about, so a visible page
 * on it needs no notification. */
export function routeShows(route: Route | null, target: AlertTarget): boolean {
  if (!route) return false;
  const wanted = targetRoute(target);
  switch (wanted.page) {
    case "chat":
      return route.page === "chat" && route.user === wanted.user;
    case "rooms":
      return route.page === "rooms" && route.room === wanted.room;
    case "browse":
      return route.page === "browse" && route.user === wanted.user;
    case "transfers":
      return route.page === "transfers" && route.uploads === wanted.uploads;
    default:
      return false;
  }
}
