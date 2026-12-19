import { Fragment, useEffect, useRef, useState } from "react";
import type { AppState } from "../api/types";
import { type Section, useNavigation, useSeek, useSocket } from "../store";
import { Icon, IconButton } from "./Icon";

const TABS: { id: Section; label: string }[] = [
  { id: "search", label: "Search" },
  { id: "transfers", label: "Transfers" },
  { id: "browse", label: "Browse" },
  { id: "chat", label: "Messages" },
  { id: "rooms", label: "Rooms" },
  { id: "users", label: "Users" },
];

const MAC = typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform);

/** Unread lines for the chat sections, running transfers for Transfers. */
function count(state: AppState, section: Section): number {
  if (section === "rooms") return Object.values(state.rooms).reduce((sum, room) => sum + (room?.unread ?? 0), 0);
  if (section === "chat") return Object.values(state.private_chats).reduce((sum, chat) => sum + (chat?.unread ?? 0), 0);
  if (section === "transfers") return Object.values(state.transfers).filter((t) => t?.state.type === "InProgress").length;
  return 0;
}

export function TopBar() {
  const { state } = useSeek();
  const socket = useSocket();
  const { section, go, selectSearch } = useNavigation();
  const [query, setQuery] = useState("");
  const field = useRef<HTMLInputElement>(null);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const typing = event.target instanceof HTMLElement && event.target.closest("input, textarea, select") !== null;
      if ((event.key === "k" && (MAC ? event.metaKey : event.ctrlKey)) || (event.key === "/" && !typing)) {
        event.preventDefault();
        field.current?.focus();
        field.current?.select();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  return (
    <header className="top-bar">
      <span className="wordmark">seek</span>
      <nav className="top-tabs">
        {TABS.map(({ id, label }) => {
          const n = count(state, id);
          return (
            <Fragment key={id}>
              {/* Search, Transfers and Browse are the daily work; a hairline sets the social sections apart. */}
              {id === "chat" && <span className="hairline" />}
              <button type="button" className={`top-tab${section === id ? " active" : ""}`} onClick={() => go(id)}>
                {label}
                {n > 0 && <span className="count">{n}</span>}
              </button>
            </Fragment>
          );
        })}
      </nav>
      <span className="grow" />
      <form
        className="top-search"
        onSubmit={(event) => {
          event.preventDefault();
          const text = query.trim();
          if (text.length < 3) return;
          const id = socket.search(text);
          if (id === null) return;
          selectSearch(id);
          setQuery("");
          go("search");
        }}
      >
        <Icon name="search" size={14} />
        <input
          ref={field}
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          placeholder="Search the network"
          aria-label="Search the network (three letters or more)"
        />
        <kbd>{MAC ? "⌘K" : "Ctrl K"}</kbd>
      </form>
      <IconButton name="settings" label="Settings" active={section === "settings"} onClick={() => go("settings")} />
    </header>
  );
}
