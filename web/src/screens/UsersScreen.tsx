import { useState } from "react";
import type { Command } from "../api/types";
import { UserActions } from "../components/UserMenu";
import { useSeek, useSocket } from "../store";

type ListKey = "buddies" | "banned" | "ignored";

const LISTS: { key: ListKey; title: string; add: (u: string) => Command; remove: (u: string) => Command; hint: string }[] = [
  {
    key: "buddies",
    title: "Buddies",
    add: (u) => ({ type: "AddBuddy", data: u }),
    remove: (u) => ({ type: "RemoveBuddy", data: u }),
    hint: "Seek tells you when buddies come online.",
  },
  {
    key: "banned",
    title: "Banned",
    add: (u) => ({ type: "BanUser", data: u }),
    remove: (u) => ({ type: "UnbanUser", data: u }),
    hint: "Banned users can't download from you or see your results.",
  },
  {
    key: "ignored",
    title: "Ignored",
    add: (u) => ({ type: "IgnoreUser", data: u }),
    remove: (u) => ({ type: "UnignoreUser", data: u }),
    hint: "You won't see messages or results from ignored users.",
  },
];

export function UsersScreen() {
  const socket = useSocket();
  const { state } = useSeek();
  const [names, setNames] = useState<Record<ListKey, string>>({ buddies: "", banned: "", ignored: "" });
  const users = state.settings?.users;

  return (
    <section className="screen columns">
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
                  <span className="grow">{user}</span>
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
