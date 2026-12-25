import { BrowseScreen } from "../screens/BrowseScreen";
import { ChatScreen } from "../screens/ChatScreen";
import { LoginScreen } from "../screens/LoginScreen";
import { RoomsScreen } from "../screens/RoomsScreen";
import { SearchScreen } from "../screens/SearchScreen";
import { SettingsScreen } from "../screens/SettingsScreen";
import { TransfersScreen } from "../screens/TransfersScreen";
import { UsersScreen } from "../screens/UsersScreen";
import type { ShellRoute } from "../router";
import { AppearanceContext, useSeek, useSocket } from "../store";
import { useAppearance } from "../theme";
import { Deck } from "./Deck";
import { Toasts } from "./Toasts";
import { TopBar } from "./TopBar";
import { UserCards } from "./UserCard";

export function Shell({ route, onForgetToken }: { route: ShellRoute; onForgetToken: () => void }) {
  const { state, link } = useSeek();
  const socket = useSocket();
  const appearance = useAppearance(socket, state.settings);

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
      <UserCards>
        <div className="shell">
          <TopBar page={route.page} />
          <main className="content">
            {route.page === "search" && <SearchScreen route={route} />}
            {route.page === "transfers" && <TransfersScreen route={route} />}
            {route.page === "rooms" && <RoomsScreen route={route} />}
            {route.page === "chat" && <ChatScreen route={route} />}
            {route.page === "browse" && <BrowseScreen route={route} />}
            {route.page === "users" && <UsersScreen route={route} />}
            {route.page === "settings" && <SettingsScreen route={route} onForgetToken={onForgetToken} />}
          </main>
          <Deck />
        </div>
      </UserCards>
      <Toasts />
    </AppearanceContext.Provider>
  );
}
