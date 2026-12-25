import { useEffect, useState } from "react";
import type { ChatLine } from "../api/types";
import { copyText } from "../clipboard";
import { formatTime } from "../format";
import { UNSUPPORTED_MESSAGE } from "../message";
import { useAppearanceColors } from "../store";
import { nameColor } from "../theme";
import { UserName } from "./UserCard";

export function Message({ line }: { line: ChatLine }) {
  const colors = useAppearanceColors();
  const content = line.content;
  const author = <UserName className="author" username={line.username} style={{ color: nameColor(line.username, colors) }} />;
  return (
    <div className={`message${line.incoming ? "" : " own"}`}>
      <span className="time">{formatTime(line.time)}</span>
      {content?.type === "Action" ? (
        <span className="text action">
          {author} {content.data}
        </span>
      ) : (
        <>
          {author}
          <Said line={line} />
        </>
      )}
    </div>
  );
}

function Said({ line }: { line: ChatLine }) {
  const content = line.content;
  switch (content?.type) {
    case "Text":
      return <span className="text">{content.data}</span>;
    case "Reply": {
      const { to, quote, text } = content.data;
      return (
        <span className="text">
          <span className="quote">{quote ? `Reply to ${to}: ${quote}` : `Reply to ${to}`}</span>
          {text}
        </span>
      );
    }
    case "Reaction":
      return (
        <span className="text muted">
          reacted {content.data.emoji} to a message from {content.data.to}
        </span>
      );
    case "Activity":
      return <span className="text muted">{content.data}</span>;
    case "Unsupported":
      return <Unsupported original={line.text} />;
    default:
      return <span className="text">{line.text}</span>;
  }
}

function Unsupported({ original }: { original: string }) {
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 2000);
    return () => clearTimeout(timer);
  }, [copied]);
  return (
    <button
      type="button"
      className="link unsupported"
      title="Copy the original message"
      onClick={() => void copyText(original).then(setCopied)}
    >
      {copied ? "Original message copied" : UNSUPPORTED_MESSAGE}
    </button>
  );
}
