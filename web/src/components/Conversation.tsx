import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { ChatLine, ChatTarget } from "../api/types";
import { gapText, withGaps } from "../chat";
import { formatDateTime, formatTime } from "../format";
import { useAppearanceColors, useSeek, useSocket } from "../store";
import { nameColor } from "../theme";

const PAGE = 100;

/** Lines loaded from seekd's database, older than what the state holds. */
interface Older {
  key: string;
  lines: ChatLine[];
  more: boolean;
}

export function Conversation({
  target,
  messages,
  placeholder,
  onSend,
}: {
  target: ChatTarget;
  messages: ChatLine[];
  placeholder: string;
  onSend: (text: string) => void;
}) {
  const [text, setText] = useState("");
  const colors = useAppearanceColors();
  const socket = useSocket();
  const { state, capabilities } = useSeek();
  const key = JSON.stringify(target);
  const [loaded, setLoaded] = useState<Older | null>(null);
  const [loading, setLoading] = useState(false);
  const older = loaded?.key === key ? loaded : { key, lines: [], more: true };
  const lines = [...older.lines, ...messages];
  const end = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const heightBeforeLoad = useRef<number | null>(null);

  useEffect(() => {
    end.current?.scrollIntoView({ block: "end" });
  }, [messages]);

  // Keeps the lines in view where they were when older ones go above them.
  useLayoutEffect(() => {
    const element = list.current;
    if (element && heightBeforeLoad.current !== null) {
      element.scrollTop += element.scrollHeight - heightBeforeLoad.current;
      heightBeforeLoad.current = null;
    }
  }, [older.lines.length]);

  const loadOlder = async () => {
    const before = lines[0]?.time ?? null;
    const skip = before === null ? 0 : lines.filter((line) => line.time === before).length;
    setLoading(true);
    const page = await socket.loadHistory(target, before, skip, PAGE);
    setLoading(false);
    if (!page) return;
    heightBeforeLoad.current = list.current?.scrollHeight ?? null;
    setLoaded({ key, lines: [...page.lines, ...older.lines], more: page.more });
  };

  return (
    <div className="conversation">
      <div className="messages" ref={list}>
        {capabilities.store && older.more && lines.length > 0 && (
          <button type="button" className="link older" disabled={loading} onClick={() => void loadOlder()}>
            {loading ? "Loading…" : "Load older messages"}
          </button>
        )}
        {lines.length === 0 && <p className="empty">No messages yet.</p>}
        {withGaps(lines, state.gaps).map((item, index) =>
          item.kind === "gap" ? (
            <div key={index} className="gap" role="note">
              {gapText(item, formatDateTime)}
            </div>
          ) : (
            <div key={index} className={`message${item.line.incoming ? "" : " own"}`}>
              <span className="time">{formatTime(item.line.time)}</span>
              <span className="author" style={{ color: nameColor(item.line.username, colors) }}>
                {item.line.username}
              </span>
              <span className="text">{item.line.text}</span>
            </div>
          ),
        )}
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
