import { useMemo, useState } from "react";
import { BrowseScreen } from "../screens/BrowseScreen";
import { ChatScreen } from "../screens/ChatScreen";
import { LoginScreen } from "../screens/LoginScreen";
import { RoomsScreen } from "../screens/RoomsScreen";
import { SearchScreen } from "../screens/SearchScreen";
import { SettingsScreen } from "../screens/SettingsScreen";
import { TransfersScreen } from "../screens/TransfersScreen";
import { UsersScreen } from "../screens/UsersScreen";
import { AppearanceContext, NavigationContext, type Navigation, type Section, useSeek, useSocket } from "../store";
import { useAppearance } from "../theme";
import { Deck } from "./Deck";
import { Toasts } from "./Toasts";
import { TopBar } from "./TopBar";

export function Shell({ onForgetToken }: { onForgetToken: () => void }) {
  const { state, link } = useSeek();
  const socket = useSocket();
  const appearance = useAppearance(socket, state.settings);
  const [section, setSection] = useState<Section>("search");
  const [chatWith, setChatWith] = useState<string | null>(null);
  const [selectedSearch, selectSearch] = useState<number | null>(null);

  const navigation = useMemo<Navigation>(
    () => ({
      section,
      chatWith,
      go: (next, user) => {
        setSection(next);
        if (user !== undefined) setChatWith(user);
      },
      selectedSearch,
      selectSearch,
    }),
    [section, chatWith, selectedSearch],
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
    <AppearanceContext.Provider value={appearance}>
      <NavigationContext.Provider value={navigation}>
        <div className="shell">
          <TopBar />
          <main className="content">
            {section === "search" && <SearchScreen />}
            {section === "transfers" && <TransfersScreen />}
            {section === "rooms" && <RoomsScreen />}
            {section === "chat" && <ChatScreen />}
            {section === "browse" && <BrowseScreen />}
            {section === "users" && <UsersScreen />}
            {section === "settings" && <SettingsScreen onForgetToken={onForgetToken} />}
          </main>
          <Deck />
        </div>
        <Toasts />
      </NavigationContext.Provider>
    </AppearanceContext.Provider>
  );
}
