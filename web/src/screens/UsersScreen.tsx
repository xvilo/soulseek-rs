import { useEffect, useState } from "react";
import { Link } from "../components/Link";
import { Avatar, LISTS, useAskAbout, UserFacts, UserStatusLine, type ListKey } from "../components/UserFacts";
import { UserActions, UserLink } from "../components/UserMenu";
import type { RouteOf } from "../router";
import { useSeek, useSocket } from "../store";

/** How long to wait before saying someone didn't answer; seekd keeps
 * waiting, and a late answer still shows. */
const PATIENCE_MS = 20_000;

function UserDetails({ username }: { username: string }) {
  const socket = useSocket();
  const { state } = useSeek();
  const [waitedLong, setWaitedLong] = useState(false);
  useAskAbout(username);
  useEffect(() => {
    const timer = setTimeout(() => setWaitedLong(true), PATIENCE_MS);
    return () => clearTimeout(timer);
  }, []);
  const users = state.settings?.users;

  return (
    <div className="card wide">
      <div className="toolbar">
        <Avatar username={username} />
        <div className="grow">
          <h2>{username}</h2>
          <UserStatusLine username={username} />
        </div>
        <UserActions username={username} />
        <Link className="link" to={{ page: "users", user: null }}>
          Close
        </Link>
      </div>
      <UserFacts username={username} waitedLong={waitedLong} />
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
      {route.user && <UserDetails key={route.user} username={route.user} />}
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
