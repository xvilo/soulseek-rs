import { useCallback, useEffect, useMemo, useRef } from "react";
import type { Command } from "../api/types";
import { formatSpeed } from "../format";
import { initials, knownUser, pictureType, roomsWith } from "../people";
import { useAppearanceColors, useLoggedIn, useSeek, useSocket } from "../store";
import { nameColor } from "../theme";

export type ListKey = "buddies" | "banned" | "ignored";

export const LISTS: {
  key: ListKey;
  title: string;
  add: (u: string) => Command;
  remove: (u: string) => Command;
  hint: string;
  actions: [string, string];
}[] = [
  {
    key: "buddies",
    title: "Buddies",
    add: (u) => ({ type: "AddBuddy", data: u }),
    remove: (u) => ({ type: "RemoveBuddy", data: u }),
    hint: "Seek tells you when buddies come online.",
    actions: ["Add buddy", "Remove buddy"],
  },
  {
    key: "banned",
    title: "Banned",
    add: (u) => ({ type: "BanUser", data: u }),
    remove: (u) => ({ type: "UnbanUser", data: u }),
    hint: "Banned users can't download from you or see your results.",
    actions: ["Ban", "Unban"],
  },
  {
    key: "ignored",
    title: "Ignored",
    add: (u) => ({ type: "IgnoreUser", data: u }),
    remove: (u) => ({ type: "UnignoreUser", data: u }),
    hint: "You won't see messages or results from ignored users.",
    actions: ["Ignore", "Stop ignoring"],
  },
];

/** Asks the server and the user about someone, once per visit. */
export function useAskAbout(user: string) {
  const socket = useSocket();
  const loggedIn = useLoggedIn();
  const asked = useRef<string | null>(null);
  useEffect(() => {
    if (!loggedIn || asked.current === user) return;
    if (!socket.askAbout(user)) return;
    asked.current = user;
  }, [socket, loggedIn, user]);
}

export function useOwnName(): string | null {
  const { state } = useSeek();
  return state.connection.type === "LoggedIn" ? state.connection.data.username : null;
}

export function Avatar({ username }: { username: string }) {
  const { state } = useSeek();
  const colors = useAppearanceColors();
  const bytes = state.user_infos[username]?.picture;
  const type = useMemo(() => bytes && pictureType(bytes), [bytes]);
  const show = useCallback(
    (image: HTMLImageElement) => {
      if (!bytes || !type) return;
      const url = URL.createObjectURL(new Blob([new Uint8Array(bytes)], { type }));
      image.src = url;
      return () => URL.revokeObjectURL(url);
    },
    [bytes, type],
  );
  if (type) return <img className="avatar" ref={show} alt="" />;
  return (
    <span className="avatar" aria-hidden="true" style={{ color: nameColor(username, colors) }}>
      {initials(username)}
    </span>
  );
}

export function UserStatusLine({ username }: { username: string }) {
  const { state } = useSeek();
  const known = knownUser(state, username);
  const tone = known?.status === "Online" ? "success" : known?.status === "Away" ? "warning" : "muted";
  return (
    <span className="user-status muted">
      <span className={`dot ${tone}`} />
      {[
        known?.status ?? "Asking the server…",
        known?.privileged ? "privileged" : null,
        useOwnName() === username ? "this is you" : null,
      ]
        .filter(Boolean)
        .join(" · ")}
    </span>
  );
}

export function UserFacts({ username, waitedLong }: { username: string; waitedLong: boolean }) {
  const { state } = useSeek();
  const own = useOwnName() === username;
  const stats = knownUser(state, username)?.stats;
  const info = state.user_infos[username];
  const rooms = roomsWith(state, username);
  const gaveUp = waitedLong || state.user_info_failures[username] !== undefined;
  const description = (own ? state.settings?.profile.description : info?.description)?.trim();
  return (
    <>
      {description && <p className="user-description">{description}</p>}
      <dl className="facts">
        {stats && (
          <>
            <dt>Shares</dt>
            <dd>
              {stats.files.toLocaleString("en-US")} files in {stats.dirs.toLocaleString("en-US")} folders
            </dd>
            <dt>Speed</dt>
            <dd>{formatSpeed(stats.avg_speed)}</dd>
          </>
        )}
        {!own && (
          <>
            <dt>Uploads</dt>
            <dd>
              {info
                ? `${info.upload_slots} slots, ${info.slots_free ? "free" : "all busy"}, ${info.queue_size.toLocaleString("en-US")} queued`
                : gaveUp
                  ? "Didn't answer"
                  : "Asking them…"}
            </dd>
          </>
        )}
        {rooms.length > 0 && (
          <>
            <dt>Rooms</dt>
            <dd>{rooms.join(", ")}</dd>
          </>
        )}
      </dl>
    </>
  );
}
