import { useEffect, useRef, useState } from "react";
import { Conversation } from "../components/Conversation";
import { Link } from "../components/Link";
import { UserName } from "../components/UserCard";
import { UserActions } from "../components/UserMenu";
import { navigate, type RouteOf } from "../router";
import { useLoggedIn, useSeek, useSocket } from "../store";

function openRoom(room: string) {
  navigate({ page: "rooms", room });
}

function RoomDirectory() {
  const socket = useSocket();
  const { state } = useSeek();
  const [filter, setFilter] = useState("");
  const [name, setName] = useState("");
  const needle = filter.trim().toLowerCase();
  const rooms = state.room_list
    .filter((room) => !needle || room.name.toLowerCase().includes(needle))
    .sort((a, b) => b.user_count - a.user_count);

  useEffect(() => {
    if (state.room_list.length === 0) socket.send({ type: "RefreshRoomList" });
  }, [socket, state.room_list.length]);

  return (
    <div className="pane">
      <form
        className="toolbar"
        onSubmit={(event) => {
          event.preventDefault();
          if (name.trim()) openRoom(name.trim());
          setName("");
        }}
      >
        <input className="grow" placeholder="Join or create a room" value={name} onChange={(e) => setName(e.target.value)} />
        <button type="submit" disabled={!name.trim()}>
          Join
        </button>
      </form>
      <div className="toolbar">
        <input className="grow" placeholder="Filter rooms" value={filter} onChange={(e) => setFilter(e.target.value)} />
        <button onClick={() => socket.send({ type: "RefreshRoomList" })}>Refresh</button>
      </div>
      <ul className="list scroll">
        {rooms.map((room) => (
          <li key={room.name}>
            <span className="grow">
              <Link to={{ page: "rooms", room: room.name }}>{room.name}</Link> {room.private && <span className="pill">private</span>}
            </span>
            <span className="muted">{room.user_count}</span>
            <button onClick={() => openRoom(room.name)}>{state.rooms[room.name] ? "Open" : "Join"}</button>
          </li>
        ))}
      </ul>
    </div>
  );
}

/** Joins the room a link opens, once per visit; a room left while it's open
 * (here or in another app) closes it instead of joining again. Losing the
 * server starts the visit over, since seekd may come back without the room. */
function useRoomFromLink(current: string | null, joined: boolean) {
  const socket = useSocket();
  const loggedIn = useLoggedIn();
  const requested = useRef<string | null>(null);
  const present = useRef<string | null>(null);

  useEffect(() => {
    if (current === null || !loggedIn) {
      requested.current = null;
      return;
    }
    if (requested.current === current) return;
    if (!socket.getSnapshot().state.rooms[current] && !socket.send({ type: "JoinRoom", data: current })) return;
    requested.current = current;
  }, [socket, loggedIn, current]);

  useEffect(() => {
    if (!loggedIn) {
      present.current = null;
    } else if (current !== null && joined) {
      present.current = current;
    } else if (current !== null && present.current === current) {
      present.current = null;
      navigate({ page: "rooms", room: null }, { replace: true });
    }
  }, [loggedIn, current, joined]);
}

export function RoomsScreen({ route }: { route: RouteOf<"rooms"> }) {
  const socket = useSocket();
  const { state } = useSeek();
  const joined = Object.keys(state.rooms).sort();
  const current = route.room;
  const room = current ? state.rooms[current] : undefined;
  useRoomFromLink(current, room !== undefined);

  useEffect(() => {
    if (current && room && room.unread > 0) socket.markRoomRead(current);
  }, [socket, current, room]);

  return (
    <section className="screen split">
      <aside className="side-list">
        <Link className={`side-item${current === null ? " active" : ""}`} to={{ page: "rooms", room: null }}>
          All rooms
        </Link>
        {joined.map((name) => (
          <Link key={name} className={`side-item${current === name ? " active" : ""}`} to={{ page: "rooms", room: name }}>
            <span className={`grow${state.rooms[name]?.joined === false ? " muted" : ""}`}>#{name}</span>
            {(state.rooms[name]?.unread ?? 0) > 0 && <span className="badge">{state.rooms[name]?.unread}</span>}
          </Link>
        ))}
        {current && !room && (
          <span className="side-item active">
            <span className="grow">#{current}</span>
          </span>
        )}
      </aside>
      {current && room ? (
        <div className="room">
          <div className="toolbar">
            <strong className="grow">#{current}</strong>
            <button
              onClick={() => {
                navigate({ page: "rooms", room: null }, { replace: true });
                socket.send({ type: "LeaveRoom", data: current });
              }}
            >
              Leave
            </button>
          </div>
          <div className="room-body">
            <Conversation
              target={{ type: "Room", data: current }}
              messages={room.messages}
              placeholder={`Message #${current}`}
              onSend={(text) => socket.send({ type: "SayInRoom", data: { room: current, text } })}
              readOnly={room.joined === false ? `Rejoining #${current}…` : undefined}
            />
            <ul className="members list scroll">
              {[...room.members]
                .sort((a, b) => a.username.localeCompare(b.username))
                .map((member) => (
                  <li key={member.username}>
                    <span className={`dot ${member.status === "Online" ? "success" : member.status === "Away" ? "warning" : "muted"}`} />
                    <UserName className="grow" username={member.username} />
                    <UserActions username={member.username} />
                  </li>
                ))}
            </ul>
          </div>
        </div>
      ) : current ? (
        <p className="empty">Joining #{current}…</p>
      ) : (
        <RoomDirectory />
      )}
    </section>
  );
}
