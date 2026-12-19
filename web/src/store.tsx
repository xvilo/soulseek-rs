import { createContext, useContext, useSyncExternalStore } from "react";
import type { SeekSocket, Snapshot } from "./api/socket";
import type { Appearance } from "./theme";

export type Section = "search" | "transfers" | "rooms" | "chat" | "browse" | "users" | "settings";

export interface Navigation {
  section: Section;
  chatWith: string | null;
  go: (section: Section, chatWith?: string) => void;
  /** The search to show after a query typed in the top bar. */
  selectedSearch: number | null;
  selectSearch: (id: number | null) => void;
}

export const SocketContext = createContext<SeekSocket | null>(null);
export const NavigationContext = createContext<Navigation | null>(null);
export const AppearanceContext = createContext<Appearance | null>(null);

export function useAppearanceColors(): Appearance["colors"] | undefined {
  return useContext(AppearanceContext)?.colors;
}

export function useSocket(): SeekSocket {
  const socket = useContext(SocketContext);
  if (!socket) throw new Error("useSocket outside SocketContext");
  return socket;
}

export function useSeek(): Snapshot {
  const socket = useSocket();
  return useSyncExternalStore(socket.subscribe, socket.getSnapshot);
}

export function useNavigation(): Navigation {
  const navigation = useContext(NavigationContext);
  if (!navigation) throw new Error("useNavigation outside NavigationContext");
  return navigation;
}

export function useUserActions() {
  const socket = useSocket();
  const { go } = useNavigation();
  return {
    browse(username: string) {
      if (socket.browse(username)) go("browse");
    },
    message(username: string) {
      go("chat", username);
    },
  };
}
