import { createContext, useContext, useSyncExternalStore } from "react";
import type { SeekSocket, Snapshot } from "./api/socket";
import type { Appearance } from "./theme";

export const SocketContext = createContext<SeekSocket | null>(null);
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

/** Whether a command sent now reaches the Soulseek server; pages opened from
 * a link wait for this before they join, browse or ask. */
export function useLoggedIn(): boolean {
  const { state, link } = useSeek();
  return link === "open" && state.connection.type === "LoggedIn";
}
