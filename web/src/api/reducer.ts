import type { AppState, ChatLine, Event, Gap, Room, SearchTab } from "./types";
import type { PrivateChat } from "./generated/PrivateChat";
import { isShown } from "../message";

export const MAX_CHAT_LINES = 1000;
const MAX_NOTICES = 100;
export const MAX_GAPS = 100;

export function emptyState(): AppState {
  return {
    connection: { type: "Disconnected", data: { reason: null } },
    logged_in_elsewhere: false,
    port: { type: "Unknown" },
    port_check: null,
    searches: [],
    transfers: {},
    room_list: [],
    rooms: {},
    private_chats: {},
    users: {},
    browses: {},
    user_infos: {},
    user_info_failures: {},
    shared: null,
    settings: null,
    notices: [],
    gaps: [],
  };
}

function pushCapped<T>(items: T[], item: T, cap: number): T[] {
  const next = items.length >= cap ? items.slice(items.length - cap + 1) : items.slice();
  next.push(item);
  return next;
}

function without<V>(record: { [key: string]: V }, key: string): { [key: string]: V } {
  const next = { ...record };
  delete next[key];
  return next;
}

function emptyRoom(): Room {
  return { members: [], messages: [], unread: 0, joined: false };
}

function addLine<T extends Room | PrivateChat>(conversation: T, line: ChatLine): T {
  return {
    ...conversation,
    unread: conversation.unread + (line.incoming && isShown(line) ? 1 : 0),
    messages: pushCapped(conversation.messages, line, MAX_CHAT_LINES),
  };
}

function prependHistory<T extends Room | PrivateChat>(conversation: T, older: ChatLine[]): T {
  const messages = [...older, ...conversation.messages];
  return { ...conversation, messages: messages.slice(Math.max(0, messages.length - MAX_CHAT_LINES)) };
}

function sameGap(a: Gap, b: Gap): boolean {
  return a.from === b.from && a.to === b.to && a.reason === b.reason;
}

function addGap(gaps: Gap[], gap: Gap): Gap[] {
  if (gaps.some((other) => sameGap(other, gap))) return gaps;
  let at = gaps.length;
  while (at > 0 && gaps[at - 1]!.from > gap.from) at--;
  const next = [...gaps.slice(0, at), gap, ...gaps.slice(at)];
  return next.slice(Math.max(0, next.length - MAX_GAPS));
}

export function startSearch(state: AppState, id: number, query: string): AppState {
  const tab: SearchTab = { id, query, results: [] };
  return { ...state, searches: [...state.searches, tab] };
}

export function closeSearch(state: AppState, id: number): AppState {
  return { ...state, searches: state.searches.filter((tab) => tab.id !== id) };
}

export function startBrowse(state: AppState, username: string): AppState {
  return { ...state, browses: { ...state.browses, [username]: { type: "Loading" } } };
}

export function closeBrowse(state: AppState, username: string): AppState {
  return { ...state, browses: without(state.browses, username) };
}

export function forgetUserInfoFailure(state: AppState, username: string): AppState {
  if (state.user_info_failures[username] === undefined) return state;
  return { ...state, user_info_failures: without(state.user_info_failures, username) };
}

export function closePrivateChat(state: AppState, username: string): AppState {
  return { ...state, private_chats: without(state.private_chats, username) };
}

export function markPrivateChatRead(state: AppState, username: string): AppState {
  const chat = state.private_chats[username];
  if (!chat || chat.unread === 0) return state;
  return { ...state, private_chats: { ...state.private_chats, [username]: { ...chat, unread: 0 } } };
}

export function markRoomRead(state: AppState, name: string): AppState {
  const room = state.rooms[name];
  if (!room || room.unread === 0) return state;
  return { ...state, rooms: { ...state.rooms, [name]: { ...room, unread: 0 } } };
}

// Lines are matched rather than compared by time: private lines carry the
// server's clock, the rest the daemon's.
function unreadAfter(lines: ChatLine[], lastSeen: ChatLine | undefined): number {
  let start = 0;
  if (lastSeen) {
    for (let index = lines.length - 1; index >= 0; index--) {
      const line = lines[index];
      if (
        line &&
        line.time === lastSeen.time &&
        line.text === lastSeen.text &&
        line.username === lastSeen.username &&
        line.incoming === lastSeen.incoming
      ) {
        start = index + 1;
        break;
      }
    }
  }
  return lines.slice(start).filter((line) => line.incoming && isShown(line)).length;
}

function replaceShared(state: AppState, other: AppState): AppState {
  const rooms: { [key: string]: Room } = {};
  for (const [name, room] of Object.entries(other.rooms)) {
    if (!room) continue;
    const mine = state.rooms[name];
    const unread = mine ? mine.unread + unreadAfter(room.messages, mine.messages[mine.messages.length - 1]) : 0;
    rooms[name] = { ...room, unread };
  }
  const privateChats: { [key: string]: PrivateChat } = {};
  for (const [username, chat] of Object.entries(other.private_chats)) {
    if (!chat) continue;
    const mine = state.private_chats[username];
    let unread: number;
    if (mine) unread = mine.unread + unreadAfter(chat.messages, mine.messages[mine.messages.length - 1]);
    else unread = state.settings === null ? 0 : unreadAfter(chat.messages, undefined);
    privateChats[username] = { ...chat, unread };
  }

  return {
    ...other,
    rooms,
    private_chats: privateChats,
    searches: state.searches,
    browses: state.browses,
    user_infos: state.user_infos,
    user_info_failures: state.user_info_failures,
    connection: state.connection,
  };
}

export function applyEvent(state: AppState, event: Event): AppState {
  switch (event.type) {
    case "Connection": {
      const connection = event.data;
      let next: AppState = { ...state, connection };
      if (connection.type === "Connecting") next.logged_in_elsewhere = false;
      if (connection.type === "Disconnected" || connection.type === "Reconnecting") {
        const rooms: { [key: string]: Room } = {};
        for (const [name, room] of Object.entries(state.rooms)) {
          if (room) rooms[name] = { ...room, members: [], joined: false };
        }
        next = { ...next, rooms };
      }
      return next;
    }
    case "LoggedInElsewhere":
      return { ...state, logged_in_elsewhere: true };
    case "Port":
      return { ...state, port: event.data };
    case "PortCheck":
      return { ...state, port_check: event.data };
    case "SearchResults": {
      const { id, results } = event.data;
      if (!state.searches.some((tab) => tab.id === id)) return state;
      return {
        ...state,
        searches: state.searches.map((tab) =>
          tab.id === id ? { ...tab, results: [...tab.results, ...results] } : tab,
        ),
      };
    }
    case "TransferUpdated":
      return { ...state, transfers: { ...state.transfers, [event.data.id]: event.data } };
    case "TransferRemoved": {
      const transfers = { ...state.transfers };
      delete transfers[event.data];
      return { ...state, transfers };
    }
    case "BrowseResult":
      return {
        ...state,
        browses: { ...state.browses, [event.data.username]: { type: "Loaded", data: event.data.folders } },
      };
    case "BrowseFailed":
      return {
        ...state,
        browses: { ...state.browses, [event.data.username]: { type: "Failed", data: event.data.reason } },
      };
    case "UserInfo":
      return {
        ...state,
        user_infos: { ...state.user_infos, [event.data.username]: event.data.info },
        user_info_failures: without(state.user_info_failures, event.data.username),
      };
    case "UserInfoFailed":
      return {
        ...state,
        user_info_failures: { ...state.user_info_failures, [event.data.username]: event.data.reason },
      };
    case "UserStatus": {
      const { username, status, privileged } = event.data;
      const previous = state.users[username];
      return {
        ...state,
        users: { ...state.users, [username]: { stats: previous?.stats ?? null, status, privileged } },
      };
    }
    case "UserStats": {
      const { username, stats } = event.data;
      const previous = state.users[username] ?? { status: "Online" as const, privileged: false, stats: null };
      return { ...state, users: { ...state.users, [username]: { ...previous, stats } } };
    }
    case "PrivateMessage": {
      const { username, line } = event.data;
      const chat = state.private_chats[username] ?? { messages: [], unread: 0 };
      return { ...state, private_chats: { ...state.private_chats, [username]: addLine(chat, line) } };
    }
    case "RoomList":
      return { ...state, room_list: event.data };
    case "RoomJoined": {
      const { room, members } = event.data;
      const current = state.rooms[room] ?? emptyRoom();
      return { ...state, rooms: { ...state.rooms, [room]: { ...current, members, joined: true } } };
    }
    case "RoomLeft":
      return { ...state, rooms: without(state.rooms, event.data) };
    case "RoomMessage": {
      const { room, line } = event.data;
      const current = state.rooms[room] ?? emptyRoom();
      return { ...state, rooms: { ...state.rooms, [room]: addLine(current, line) } };
    }
    case "UserJoinedRoom": {
      const { room, member } = event.data;
      const current = state.rooms[room] ?? emptyRoom();
      const members = [...current.members.filter((m) => m.username !== member.username), member];
      return { ...state, rooms: { ...state.rooms, [room]: { ...current, members } } };
    }
    case "UserLeftRoom": {
      const { room, username } = event.data;
      const current = state.rooms[room];
      if (!current) return state;
      const members = current.members.filter((m) => m.username !== username);
      return { ...state, rooms: { ...state.rooms, [room]: { ...current, members } } };
    }
    case "SharesScanned":
      return { ...state, shared: [event.data.folders, event.data.files] };
    case "SharesBrowsed":
      return state;
    case "SettingsChanged":
      return { ...state, settings: event.data };
    case "StateReplaced":
      return replaceShared(state, event.data);
    case "HistoryRestored": {
      const rooms = { ...state.rooms };
      for (const [name, lines] of Object.entries(event.data.rooms)) {
        rooms[name] = prependHistory(rooms[name] ?? emptyRoom(), lines);
      }
      const privateChats = { ...state.private_chats };
      for (const [username, lines] of Object.entries(event.data.private_chats)) {
        privateChats[username] = prependHistory(privateChats[username] ?? { messages: [], unread: 0 }, lines);
      }
      const gaps = event.data.gaps.reduce(addGap, state.gaps);
      return { ...state, rooms, private_chats: privateChats, gaps };
    }
    case "GapRecorded":
      return { ...state, gaps: addGap(state.gaps, event.data) };
    case "Notice":
      return {
        ...state,
        notices: pushCapped(state.notices, { level: event.data.level, text: event.data.text }, MAX_NOTICES),
      };
  }
}
