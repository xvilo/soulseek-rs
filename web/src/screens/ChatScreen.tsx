import { useEffect, useState } from "react";
import { Conversation } from "../components/Conversation";
import { UserActions } from "../components/UserMenu";
import { useNavigation, useSeek, useSocket } from "../store";

export function ChatScreen() {
  const socket = useSocket();
  const { state } = useSeek();
  const { chatWith, go } = useNavigation();
  const [name, setName] = useState("");
  const names = Object.keys(state.private_chats).sort();
  const current = chatWith;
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
            if (name.trim()) go("chat", name.trim());
            setName("");
          }}
        >
          <input placeholder="Message a user" value={name} onChange={(e) => setName(e.target.value)} />
        </form>
        {(current && !names.includes(current) ? [current, ...names] : names).map((user) => (
          <button key={user} className={`side-item${current === user ? " active" : ""}`} onClick={() => go("chat", user)}>
            <span className="grow">{user}</span>
            {(state.private_chats[user]?.unread ?? 0) > 0 && <span className="badge">{state.private_chats[user]?.unread}</span>}
          </button>
        ))}
      </aside>
      {current ? (
        <div className="room">
          <div className="toolbar">
            <strong className="grow">{current}</strong>
            <UserActions username={current} />
            <button
              onClick={() => {
                socket.closePrivateChat(current);
                go("chat", "");
              }}
            >
              Close
            </button>
          </div>
          <Conversation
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
