import { useMemo, useState } from "react";
import type { AppState } from "../api/types";
import { BrowseScreen } from "../screens/BrowseScreen";
import { ChatScreen } from "../screens/ChatScreen";
import { LoginScreen } from "../screens/LoginScreen";
import { RoomsScreen } from "../screens/RoomsScreen";
import { SearchScreen } from "../screens/SearchScreen";
import { SettingsScreen } from "../screens/SettingsScreen";
import { TransfersScreen } from "../screens/TransfersScreen";
import { UsersScreen } from "../screens/UsersScreen";
import { NavigationContext, type Navigation, type Section, useSeek } from "../store";
import { StatusBar } from "./StatusBar";
import { Toasts } from "./Toasts";

const SECTIONS: { id: Section; label: string }[] = [
  { id: "search", label: "Search" },
  { id: "transfers", label: "Transfers" },
  { id: "rooms", label: "Rooms" },
  { id: "chat", label: "Messages" },
  { id: "browse", label: "Browse" },
  { id: "users", label: "Users" },
  { id: "settings", label: "Settings" },
];

function badge(state: AppState, section: Section): number {
  if (section === "rooms") return Object.values(state.rooms).reduce((sum, room) => sum + (room?.unread ?? 0), 0);
  if (section === "chat") return Object.values(state.private_chats).reduce((sum, chat) => sum + (chat?.unread ?? 0), 0);
  if (section === "transfers")
    return Object.values(state.transfers).filter((t) => t?.state.type === "InProgress").length;
  return 0;
}

export function Shell({ onForgetToken }: { onForgetToken: () => void }) {
  const { state, link } = useSeek();
  const [section, setSection] = useState<Section>("search");
  const [chatWith, setChatWith] = useState<string | null>(null);

  const navigation = useMemo<Navigation>(
    () => ({
      section,
      chatWith,
      go: (next, user) => {
        setSection(next);
        if (user !== undefined) setChatWith(user);
      },
    }),
    [section, chatWith],
  );

  if (link === "connecting") {
    return <div className="splash">Connecting to seekd…</div>;
  }
  if (link === "retrying" && state.settings === null) {
    return (
      <div className="splash">
        <p>seekd isn't answering. Trying again…</p>
        <button type="button" onClick={onForgetToken}>
          Use another token
        </button>
      </div>
    );
  }

  const offline = state.connection.type === "Disconnected" || state.connection.type === "Connecting";
  if (offline && link === "open") {
    return (
      <>
        <LoginScreen onForgetToken={onForgetToken} />
        <Toasts />
      </>
    );
  }

  return (
    <NavigationContext.Provider value={navigation}>
      <div className="shell">
        <nav className="sidebar">
          <div className="brand">Seek</div>
          {SECTIONS.map(({ id, label }) => {
            const count = badge(state, id);
            return (
              <button
                key={id}
                className={`nav-item${section === id ? " active" : ""}`}
                onClick={() => setSection(id)}
              >
                <span>{label}</span>
                {count > 0 && <span className="badge">{count}</span>}
              </button>
            );
          })}
        </nav>
        <div className="main">
          <StatusBar />
          <main className="content">
            {section === "search" && <SearchScreen />}
            {section === "transfers" && <TransfersScreen />}
            {section === "rooms" && <RoomsScreen />}
            {section === "chat" && <ChatScreen />}
            {section === "browse" && <BrowseScreen />}
            {section === "users" && <UsersScreen />}
            {section === "settings" && <SettingsScreen onForgetToken={onForgetToken} />}
          </main>
        </div>
      </div>
      <Toasts />
    </NavigationContext.Provider>
  );
}
