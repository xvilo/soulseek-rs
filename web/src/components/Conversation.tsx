import { useEffect, useRef, useState } from "react";
import type { ChatLine } from "../api/types";
import { formatTime } from "../format";

export function Conversation({
  messages,
  placeholder,
  onSend,
}: {
  messages: ChatLine[];
  placeholder: string;
  onSend: (text: string) => void;
}) {
  const [text, setText] = useState("");
  const end = useRef<HTMLDivElement>(null);

  useEffect(() => {
    end.current?.scrollIntoView({ block: "end" });
  }, [messages.length]);

  return (
    <div className="conversation">
      <div className="messages">
        {messages.length === 0 && <p className="empty">No messages yet.</p>}
        {messages.map((line, index) => (
          <div key={index} className={`message${line.incoming ? "" : " own"}`}>
            <span className="time">{formatTime(line.time)}</span>
            <span className="author">{line.username}</span>
            <span className="text">{line.text}</span>
          </div>
        ))}
        <div ref={end} />
      </div>
      <form
        className="composer"
        onSubmit={(event) => {
          event.preventDefault();
          if (!text.trim()) return;
          onSend(text);
          setText("");
        }}
      >
        <input className="grow" placeholder={placeholder} value={text} onChange={(event) => setText(event.target.value)} />
        <button className="primary" type="submit" disabled={!text.trim()}>
          Send
        </button>
      </form>
    </div>
  );
}
