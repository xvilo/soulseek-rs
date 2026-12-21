import { useEffect, useRef, useState } from "react";
import type { Command } from "../api/types";
import { Link } from "../components/Link";
import { UserActions, UserLink } from "../components/UserMenu";
import { formatSpeed } from "../format";
import type { RouteOf } from "../router";
import { useLoggedIn, useSeek, useSocket } from "../store";

type ListKey = "buddies" | "banned" | "ignored";

const LISTS: {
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

/** Asks the server about the user a link opens, once per visit. */
function useUserFromLink(user: string) {
  const socket = useSocket();
  const loggedIn = useLoggedIn();
  const asked = useRef<string | null>(null);
  useEffect(() => {
    if (!loggedIn || asked.current === user) return;
    if (!socket.send({ type: "WatchUser", data: user })) return;
    socket.send({ type: "GetUserInfo", data: user });
    asked.current = user;
  }, [socket, loggedIn, user]);
}

function UserCard({ username }: { username: string }) {
  const socket = useSocket();
  const { state } = useSeek();
  useUserFromLink(username);
  const presence = state.users[username];
  const info = state.user_infos[username];
  const users = state.settings?.users;
  const tone = presence?.status === "Online" ? "success" : presence?.status === "Away" ? "warning" : "muted";

  return (
    <div className="card wide">
      <div className="toolbar">
        <span className={`dot ${tone}`} />
        <h2 className="grow">{username}</h2>
        {presence?.privileged && <span className="pill">privileged</span>}
        <UserActions username={username} />
        <Link className="link" to={{ page: "users", user: null }}>
          Close
        </Link>
      </div>
      <dl className="facts">
        <dt>Status</dt>
        <dd>{presence?.status ?? "Asking the server…"}</dd>
        {presence?.stats && (
          <>
            <dt>Shares</dt>
            <dd>
              {presence.stats.files.toLocaleString()} files in {presence.stats.dirs.toLocaleString()} folders
            </dd>
            <dt>Upload speed</dt>
            <dd>{formatSpeed(presence.stats.avg_speed)}</dd>
          </>
        )}
        {info && (
          <>
            <dt>Upload slots</dt>
            <dd>
              {info.upload_slots} {info.slots_free ? "(one free)" : "(all busy)"}, {info.queue_size} queued
            </dd>
            <dt>Description</dt>
            <dd>{info.description.trim() || "None"}</dd>
          </>
        )}
      </dl>
      <div className="toolbar">
        {LISTS.map((list) => {
          const listed = users?.[list.key].includes(username) ?? false;
          return (
            <button key={list.key} onClick={() => socket.send(listed ? list.remove(username) : list.add(username))}>
              {list.actions[listed ? 1 : 0]}
            </button>
          );
        })}
      </div>
    </div>
  );
}

export function UsersScreen({ route }: { route: RouteOf<"users"> }) {
  const socket = useSocket();
  const { state } = useSeek();
  const [names, setNames] = useState<Record<ListKey, string>>({ buddies: "", banned: "", ignored: "" });
  const users = state.settings?.users;

  return (
    <section className="screen columns">
      {route.user && <UserCard key={route.user} username={route.user} />}
      {LISTS.map((list) => (
        <div key={list.key} className="card">
          <h2>{list.title}</h2>
          <p className="muted">{list.hint}</p>
          <form
            className="toolbar"
            onSubmit={(event) => {
              event.preventDefault();
              const name = names[list.key].trim();
              if (name) socket.send(list.add(name));
              setNames({ ...names, [list.key]: "" });
            }}
          >
            <input
              className="grow"
              placeholder="Username"
              value={names[list.key]}
              onChange={(e) => setNames({ ...names, [list.key]: e.target.value })}
            />
            <button type="submit">Add</button>
          </form>
          <ul className="list">
            {(users?.[list.key] ?? []).map((user) => {
              const presence = state.users[user];
              const tone = presence?.status === "Online" ? "success" : presence?.status === "Away" ? "warning" : "muted";
              return (
                <li key={user}>
                  {list.key === "buddies" && <span className={`dot ${tone}`} title={presence?.status ?? "Unknown"} />}
                  <UserLink className="grow" username={user} />
                  <UserActions username={user} />
                  <button onClick={() => socket.send(list.remove(user))}>Remove</button>
                </li>
              );
            })}
          </ul>
        </div>
      ))}
    </section>
  );
}
