import { useId, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode, type RefObject } from "react";
import { closedCode, rememberEmoji, replaceCodes, search, typedCode, type Emoji, type Found, type Range } from "../emoji";
import { EmojiPicker } from "./EmojiPicker";
import { Icon } from "./Icon";

const PHONE = "(max-width: 720px)";

/** The message box under a conversation. */
export function Composer({
  text,
  onText,
  placeholder,
  onSend,
}: {
  text: string;
  onText: (text: string) => void;
  placeholder: string;
  onSend: (text: string) => void;
}) {
  const [selection, setSelection] = useState<Range>({ start: text.length, end: text.length });
  const [focused, setFocused] = useState(false);
  const [picking, setPicking] = useState(false);
  /** Where the code is that Escape closed the matches for. */
  const [dismissed, setDismissed] = useState<number | null>(null);
  const [highlight, setHighlight] = useState({ query: "", index: 0 });
  const box = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const caretToSet = useRef<number | null>(null);
  const listId = useId();
  const [phone] = useState(() => window.matchMedia(PHONE).matches);

  const typed = focused && !picking && selection.start === selection.end ? typedCode(text, selection.end) : null;
  const query = typed ? text.slice(typed.start + 1, typed.end) : "";
  const matches = typed && typed.start !== dismissed ? search(query, phone ? 6 : 8) : [];
  const active = highlight.query === query ? Math.min(highlight.index, matches.length - 1) : 0;

  // React puts the caret at the end when the text changes from here.
  useLayoutEffect(() => {
    if (caretToSet.current === null) return;
    if (document.activeElement === input.current) {
      input.current?.setSelectionRange(caretToSet.current, caretToSet.current);
    }
    caretToSet.current = null;
  }, [text]);

  const insert = (emoji: Emoji, { start, end }: Range, before = text) => {
    const caret = start + emoji.text.length;
    onText(before.slice(0, start) + emoji.text + before.slice(end));
    setSelection({ start: caret, end: caret });
    caretToSet.current = caret;
    rememberEmoji(emoji);
  };

  const changed = (value: string, caret: number) => {
    const closed = value.length > text.length ? closedCode(value, caret) : null;
    if (closed) {
      insert(closed.emoji, closed, value);
      return;
    }
    onText(value);
    setSelection({ start: caret, end: caret });
    if (typedCode(value, caret)?.start !== dismissed) setDismissed(null);
  };

  const send = () => {
    if (!text.trim()) return;
    onSend(replaceCodes(text));
    onText("");
    setSelection({ start: 0, end: 0 });
    setDismissed(null);
  };

  const pick = (found: Found) => {
    if (typed) insert(found.emoji, typed);
  };

  const pressed = (event: KeyboardEvent) => {
    if (event.nativeEvent.isComposing) return;
    const move = { ArrowDown: 1, ArrowUp: -1 }[event.key];
    if (matches.length === 0) {
      if (event.key === "Enter") send();
      return;
    }
    if (move) setHighlight({ query, index: (active + move + matches.length) % matches.length });
    else if (event.key === "Enter" || (event.key === "Tab" && !event.shiftKey)) pick(matches[active]!);
    else if (event.key === "Escape") setDismissed(typed!.start);
    else return;
    event.preventDefault();
  };

  const closePicker = (backToBox: boolean) => {
    setPicking(false);
    if (!backToBox) return;
    input.current?.focus();
    input.current?.setSelectionRange(selection.start, selection.end);
  };

  return (
    <div className="composer">
      <div className="message-box" ref={box}>
        <input
          ref={input}
          placeholder={placeholder}
          aria-label={placeholder}
          value={text}
          enterKeyHint="send"
          role="combobox"
          aria-autocomplete="list"
          aria-expanded={matches.length > 0}
          aria-controls={listId}
          aria-activedescendant={matches.length > 0 ? `${listId}-${active}` : undefined}
          onChange={(event) => changed(event.target.value, event.target.selectionEnd ?? event.target.value.length)}
          onSelect={(event) => {
            const { selectionStart, selectionEnd } = event.currentTarget;
            if (selectionStart !== null && selectionEnd !== null) setSelection({ start: selectionStart, end: selectionEnd });
          }}
          onKeyDown={pressed}
          onFocus={() => setFocused(true)}
          onBlur={() => setFocused(false)}
        />
        <button
          ref={button}
          type="button"
          className={`icon-button${picking ? " active" : ""}`}
          title="Emoji"
          aria-label="Emoji"
          aria-haspopup="dialog"
          aria-expanded={picking}
          onClick={() => (picking ? closePicker(!phone) : setPicking(true))}
        >
          <Icon name="smile" />
        </button>
      </div>
      <button className="primary" type="button" disabled={!text.trim()} onClick={send}>
        Send
      </button>
      {matches.length > 0 && (
        <AboveBox box={box} side="left">
          <div className="popup emoji-matches" role="listbox" aria-label="Matching emoji" id={listId}>
            {matches.map((found, index) => (
              <div
                key={found.emoji.text}
                id={`${listId}-${index}`}
                role="option"
                aria-selected={index === active}
                aria-label={found.emoji.name}
                className={`emoji-match${index === active ? " highlighted" : ""}`}
                onPointerMove={() => index !== active && setHighlight({ query, index })}
                // Keeps the message box focused.
                onPointerDown={(event) => event.preventDefault()}
                onMouseDown={(event) => event.preventDefault()}
                onClick={() => pick(found)}
              >
                <span className="emoji">{found.emoji.text}</span>
                <Code code={found.code} query={query.toLowerCase()} />
              </div>
            ))}
          </div>
        </AboveBox>
      )}
      {picking && (
        <AboveBox box={box} side="right">
          <EmojiPicker
            phone={phone}
            button={button}
            onClose={closePicker}
            onPick={(emoji, stay) => {
              insert(emoji, selection);
              if (stay) return;
              setPicking(false);
              input.current?.focus();
            }}
          />
        </AboveBox>
      )}
    </div>
  );
}

function Code({ code, query }: { code: string; query: string }) {
  const at = code.indexOf(query);
  return (
    <span className="code">
      :{at < 0 ? code : code.slice(0, at)}
      {at >= 0 && <b>{query}</b>}
      {at >= 0 && code.slice(at + query.length)}:
    </span>
  );
}

/** Holds a popup above the message box, in line with one of its sides. */
function AboveBox({ box, side, children }: { box: RefObject<HTMLElement | null>; side: "left" | "right"; children: ReactNode }) {
  const holder = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const place = () => {
      const rect = box.current?.getBoundingClientRect();
      const style = holder.current?.style;
      if (!rect || !style) return;
      style.left = side === "left" ? `${rect.left}px` : "";
      style.right = side === "right" ? `${window.innerWidth - rect.right}px` : "";
      style.bottom = `${window.innerHeight - rect.top + 8}px`;
      style.setProperty("--room", `${rect.top - 16}px`);
      style.setProperty("--box-width", `${rect.width}px`);
    };
    place();
    const observer = new ResizeObserver(place);
    if (box.current) observer.observe(box.current);
    window.addEventListener("resize", place);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", place);
    };
  }, [box, side]);
  return (
    <div className="above-box" ref={holder}>
      {children}
    </div>
  );
}
