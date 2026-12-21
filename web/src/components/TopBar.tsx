import { Fragment, useEffect, useRef, useState } from "react";
import type { AppState } from "../api/types";
import { lastRoute, navigate, type Page, pageRoute, type ShellRoute } from "../router";
import { useSeek, useSocket } from "../store";
import { Icon, IconLink } from "./Icon";
import { Link } from "./Link";

const TABS: { id: Page; label: string }[] = [
  { id: "search", label: "Search" },
  { id: "transfers", label: "Transfers" },
  { id: "browse", label: "Browse" },
  { id: "chat", label: "Messages" },
  { id: "rooms", label: "Rooms" },
  { id: "users", label: "Users" },
];

const MAC = typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform);

/** Unread lines for the chat sections, running transfers for Transfers. */
function count(state: AppState, section: Page): number {
  if (section === "rooms") return Object.values(state.rooms).reduce((sum, room) => sum + (room?.unread ?? 0), 0);
  if (section === "chat") return Object.values(state.private_chats).reduce((sum, chat) => sum + (chat?.unread ?? 0), 0);
  if (section === "transfers") return Object.values(state.transfers).filter((t) => t?.state.type === "InProgress").length;
  return 0;
}

/** Where a tab returns to: the page as it was left, unless that would join a
 * room, browse a user or search again after it was closed. */
function resume(state: AppState, page: Page): ShellRoute {
  const route = lastRoute(page);
  const gone =
    (route.page === "rooms" && route.room !== null && !state.rooms[route.room]) ||
    (route.page === "browse" && route.user !== null && !state.browses[route.user]) ||
    (route.page === "search" && route.query !== null && !state.searches.some((tab) => tab.query === route.query));
  return gone ? pageRoute(page) : route;
}

export function TopBar({ page }: { page: Page }) {
  const { state } = useSeek();
  const socket = useSocket();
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
              <Link className={`top-tab${page === id ? " active" : ""}`} to={resume(state, id)}>
                {label}
                {n > 0 && <span className="count">{n}</span>}
              </Link>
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
          if (socket.search(text) === null) return;
          setQuery("");
          navigate({ page: "search", query: text });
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
      <IconLink name="settings" label="Settings" active={page === "settings"} to={lastRoute("settings")} />
    </header>
  );
}
