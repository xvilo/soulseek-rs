import { useEffect, useState } from "react";
import { Conversation } from "../components/Conversation";
import { Link } from "../components/Link";
import { UserName } from "../components/UserCard";
import { UserActions } from "../components/UserMenu";
import { navigate, type RouteOf } from "../router";
import { useSeek, useSocket } from "../store";

export function ChatScreen({ route }: { route: RouteOf<"chat"> }) {
  const socket = useSocket();
  const { state } = useSeek();
  const [name, setName] = useState("");
  const names = Object.keys(state.private_chats).sort();
  const current = route.user;
  const chat = current ? state.private_chats[current] : undefined;

  useEffect(() => {
    if (current && chat && chat.unread > 0) socket.markPrivateChatRead(current);
  }, [socket, current, chat]);

  return (
    <section className="screen split">
      <aside className="side-list">
        <form
          onSubmit={(event) => {
            event.preventDefault();
            if (name.trim()) navigate({ page: "chat", user: name.trim() });
            setName("");
          }}
        >
          <input placeholder="Message a user" value={name} onChange={(e) => setName(e.target.value)} />
        </form>
        {(current && !names.includes(current) ? [current, ...names] : names).map((user) => (
          <Link key={user} className={`side-item${current === user ? " active" : ""}`} to={{ page: "chat", user }}>
            <span className="grow">{user}</span>
            {(state.private_chats[user]?.unread ?? 0) > 0 && <span className="badge">{state.private_chats[user]?.unread}</span>}
          </Link>
        ))}
      </aside>
      {current ? (
        <div className="room">
          <div className="toolbar">
            <strong className="grow">
              <UserName username={current} />
            </strong>
            <UserActions username={current} />
            <button
              onClick={() => {
                navigate({ page: "chat", user: null }, { replace: true });
                socket.closePrivateChat(current);
              }}
            >
              Close
            </button>
          </div>
          <Conversation
            target={{ type: "Private", data: current }}
            messages={chat?.messages ?? []}
            placeholder={`Message ${current}`}
            onSend={(text) => socket.send({ type: "SendPrivateMessage", data: { username: current, text } })}
          />
        </div>
      ) : (
        <p className="empty">Pick a conversation, or type a name to start one.</p>
      )}
    </section>
  );
}
