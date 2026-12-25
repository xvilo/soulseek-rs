import type { AppState, RoomMember, UserStatus } from "./api/types";
import type { UserPresence } from "./api/generated/UserPresence";

/** What the server told us about someone. Members of our rooms come with a
 * status and stats before we ever ask about them. */
export function knownUser(state: AppState, username: string): UserPresence | null {
  const member = Object.values(state.rooms)
    .flatMap((room) => room?.members ?? [])
    .find((member) => member.username === username);
  const presence = state.users[username];
  if (presence) return { ...presence, stats: presence.stats ?? member?.stats ?? null };
  return member ? { status: member.status, privileged: false, stats: member.stats } : null;
}

const STATUS_ORDER: UserStatus[] = ["Online", "Away", "Offline"];

/** The members by name under each status anyone has, online first. */
export function groupMembers(members: RoomMember[]): { status: UserStatus; usernames: string[] }[] {
  return STATUS_ORDER.map((status) => ({
    status,
    usernames: members
      .filter((member) => member.status === status)
      .map((member) => member.username)
      .sort((a, b) => a.localeCompare(b)),
  })).filter((group) => group.usernames.length > 0);
}

/** The rooms both we and they are in, by name. */
export function roomsWith(state: AppState, username: string): string[] {
  return Object.entries(state.rooms)
    .filter(([, room]) => room?.members.some((member) => member.username === username))
    .map(([name]) => name)
    .sort();
}

/** The same letters as `initials` in the desktop app's `model/chat.rs`. */
export function initials(username: string): string {
  const [first, second] = username.split(/[^\p{L}\p{N}]+/u).filter(Boolean).map((word) => Array.from(word));
  if (!first) return "?";
  return (second ? `${first[0]}${second[0]}` : first.slice(0, 2).join("")).toUpperCase();
}

const MAX_PICTURE_BYTES = 8 * 1024 * 1024;

const PICTURE_TYPES: [string, number[]][] = [
  ["image/png", [0x89, 0x50, 0x4e, 0x47]],
  ["image/jpeg", [0xff, 0xd8, 0xff]],
  ["image/gif", [0x47, 0x49, 0x46, 0x38]],
  ["image/bmp", [0x42, 0x4d]],
];

/** What kind of picture the bytes are, or `null` for anything else a
 * stranger may have sent. */
export function pictureType(bytes: number[]): string | null {
  if (bytes.length > MAX_PICTURE_BYTES) return null;
  const starts = (magic: number[], at = 0) => magic.every((byte, index) => bytes[at + index] === byte);
  if (starts([0x52, 0x49, 0x46, 0x46]) && starts([0x57, 0x45, 0x42, 0x50], 8)) return "image/webp";
  return PICTURE_TYPES.find(([, magic]) => starts(magic))?.[0] ?? null;
}
