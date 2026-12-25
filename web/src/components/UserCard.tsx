import { createContext, useContext, useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { useRoute } from "../router";
import { useSeek, useSocket } from "../store";
import { Link } from "./Link";
import { Avatar, LISTS, useAskAbout, UserFacts, useOwnName, UserStatusLine } from "./UserFacts";

const MARGIN = 8;
/** seekd keeps waiting longer, and a late answer still shows. */
const PATIENCE_MS = 20_000;

interface Opened {
  username: string;
  x: number;
  y: number;
  opener: HTMLElement;
}

const OpenCardContext = createContext<(card: Opened) => void>(() => {});

/** Draws the card of the last name clicked in it. */
export function UserCards({ children }: { children: ReactNode }) {
  const [card, setCard] = useState<Opened | null>(null);
  return (
    <OpenCardContext.Provider value={setCard}>
      {children}
      {card && <UserCard key={`${card.username} ${card.x} ${card.y}`} card={card} onClose={() => setCard(null)} />}
    </OpenCardContext.Provider>
  );
}

/** A username that opens the user's card, or their page in a new tab. */
export function UserName({
  username,
  className,
  style,
  title,
  children,
}: {
  username: string;
  className?: string;
  style?: CSSProperties;
  title?: string;
  /** Drawn in place of the plain name. */
  children?: ReactNode;
}) {
  const open = useContext(OpenCardContext);
  return (
    <Link
      className={`user-link${className ? ` ${className}` : ""}`}
      style={style}
      title={title}
      to={{ page: "users", user: username }}
      onClick={(event) => {
        if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
        event.preventDefault();
        const opener = event.currentTarget;
        const box = opener.getBoundingClientRect();
        const byKeyboard = event.detail === 0;
        open({ username, opener, x: byKeyboard ? box.left : event.clientX, y: byKeyboard ? box.bottom : event.clientY });
      }}
    >
      {children ?? username}
    </Link>
  );
}

function UserCard({ card, onClose }: { card: Opened; onClose: () => void }) {
  const { username, opener } = card;
  const socket = useSocket();
  const { state } = useSeek();
  const own = useOwnName() === username;
  const element = useRef<HTMLDivElement>(null);
  const [position, setPosition] = useState({ left: card.x, top: card.y });
  const [waitedLong, setWaitedLong] = useState(false);
  const [confirmBan, setConfirmBan] = useState(false);
  const route = useRoute();
  const openedOn = useRef(route);
  const close = useRef(onClose);
  useAskAbout(username);

  useEffect(() => {
    close.current = onClose;
  });

  useEffect(() => {
    if (openedOn.current !== route) close.current();
  }, [route]);

  // The card grows when the user answers, so it's kept inside the window
  // after every change.
  useLayoutEffect(() => {
    const box = element.current;
    if (!box) return;
    const place = () => {
      const left = Math.max(MARGIN, Math.min(card.x, window.innerWidth - box.offsetWidth - MARGIN));
      const top = Math.max(MARGIN, Math.min(card.y, window.innerHeight - box.offsetHeight - MARGIN));
      setPosition((old) => (old.left === left && old.top === top ? old : { left, top }));
    };
    place();
    const observer = new ResizeObserver(place);
    observer.observe(box);
    window.addEventListener("resize", place);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", place);
    };
  }, [card.x, card.y]);

  useEffect(() => {
    element.current?.focus();
    const timer = setTimeout(() => setWaitedLong(true), PATIENCE_MS);
    const pressed = (event: PointerEvent) => {
      if (!element.current?.contains(event.target as Node)) close.current();
    };
    const key = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      close.current();
      opener.focus();
    };
    document.addEventListener("pointerdown", pressed);
    document.addEventListener("keydown", key);
    return () => {
      clearTimeout(timer);
      document.removeEventListener("pointerdown", pressed);
      document.removeEventListener("keydown", key);
    };
  }, [opener]);

  return (
    <div className="user-card" role="dialog" aria-label={username} tabIndex={-1} ref={element} style={position}>
      <div className="user-card-heading">
        <Avatar username={username} />
        <div className="grow">
          <h2>{username}</h2>
          <UserStatusLine username={username} />
        </div>
      </div>
      <UserFacts username={username} waitedLong={waitedLong} />
      {!own && confirmBan && (
        <>
          <p>Ban {username}? They can't browse or download from you anymore.</p>
          <div className="toolbar">
            <button
              type="button"
              className="danger"
              onClick={() => {
                if (socket.send({ type: "BanUser", data: username })) onClose();
              }}
            >
              Ban
            </button>
            <button type="button" onClick={() => setConfirmBan(false)}>
              Cancel
            </button>
          </div>
        </>
      )}
      {!own && !confirmBan && (
        <>
          <div className="user-card-actions">
            <Link className="button primary" to={{ page: "chat", user: username }} onClick={onClose}>
              Message
            </Link>
            <Link className="button" to={{ page: "browse", user: username, folder: null }} onClick={onClose}>
              Browse files
            </Link>
          </div>
          <div className="user-card-lists">
            {[LISTS[0]!, LISTS[2]!, LISTS[1]!].map((list) => {
              const listed = state.settings?.users[list.key].includes(username) ?? false;
              return (
                <button
                  key={list.key}
                  type="button"
                  className="link"
                  onClick={() => {
                    if (list.key === "banned" && !listed) setConfirmBan(true);
                    else socket.send(listed ? list.remove(username) : list.add(username));
                  }}
                >
                  {list.actions[listed ? 1 : 0]}
                </button>
              );
            })}
          </div>
        </>
      )}
    </div>
  );
}
