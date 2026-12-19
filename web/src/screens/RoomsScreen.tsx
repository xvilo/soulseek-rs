import { useEffect, useState } from "react";
import { Conversation } from "../components/Conversation";
import { UserActions } from "../components/UserMenu";
import { useSeek, useSocket } from "../store";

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
          if (name.trim()) socket.send({ type: "JoinRoom", data: name.trim() });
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
              {room.name} {room.private && <span className="pill">private</span>}
            </span>
            <span className="muted">{room.user_count}</span>
            <button onClick={() => socket.send({ type: "JoinRoom", data: room.name })}>Join</button>
          </li>
        ))}
      </ul>
    </div>
  );
}

export function RoomsScreen() {
  const socket = useSocket();
  const { state } = useSeek();
  const joined = Object.keys(state.rooms).sort();
  const [selected, setSelected] = useState<string | null>(null);
  const current = selected && state.rooms[selected] ? selected : null;
  const room = current ? state.rooms[current] : undefined;

  useEffect(() => {
    if (current && room && room.unread > 0) socket.markRoomRead(current);
  }, [socket, current, room]);

  return (
    <section className="screen split">
      <aside className="side-list">
        <button className={`side-item${current === null ? " active" : ""}`} onClick={() => setSelected(null)}>
          All rooms
        </button>
        {joined.map((name) => (
          <button key={name} className={`side-item${current === name ? " active" : ""}`} onClick={() => setSelected(name)}>
            <span className="grow">#{name}</span>
            {(state.rooms[name]?.unread ?? 0) > 0 && <span className="badge">{state.rooms[name]?.unread}</span>}
          </button>
        ))}
      </aside>
      {current && room ? (
        <div className="room">
          <div className="toolbar">
            <strong className="grow">#{current}</strong>
            <button onClick={() => socket.send({ type: "LeaveRoom", data: current })}>Leave</button>
          </div>
          <div className="room-body">
            <Conversation
              messages={room.messages}
              placeholder={`Message #${current}`}
              onSend={(text) => socket.send({ type: "SayInRoom", data: { room: current, text } })}
            />
            <ul className="members list scroll">
              {[...room.members]
                .sort((a, b) => a.username.localeCompare(b.username))
                .map((member) => (
                  <li key={member.username}>
                    <span className={`dot ${member.status === "Online" ? "success" : member.status === "Away" ? "warning" : "muted"}`} />
                    <span className="grow">{member.username}</span>
                    <UserActions username={member.username} />
                  </li>
                ))}
            </ul>
          </div>
        </div>
      ) : (
        <RoomDirectory />
      )}
    </section>
  );
}
