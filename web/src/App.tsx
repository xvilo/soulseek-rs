import { useEffect, useMemo, useState } from "react";
import { SeekSocket, saveToken, savedToken } from "./api/socket";
import { Shell } from "./components/Shell";
import { TokenScreen } from "./screens/TokenScreen";
import { SocketContext } from "./store";

export function App() {
  const [token, setToken] = useState<string | null>(savedToken);
  const [rejected, setRejected] = useState(false);

  const socket = useMemo(() => (token ? new SeekSocket(token) : null), [token]);

  useEffect(() => {
    if (!socket) return;
    socket.start();
    const stop = socket.subscribe(() => {
      if (socket.getSnapshot().link === "rejected") {
        saveToken(null);
        setRejected(true);
        setToken(null);
      }
    });
    return () => {
      stop();
      socket.close();
    };
  }, [socket]);

  if (!socket) {
    return (
      <TokenScreen
        rejected={rejected}
        onSubmit={(value) => {
          saveToken(value);
          setRejected(false);
          setToken(value);
        }}
      />
    );
  }

  return (
    <SocketContext.Provider value={socket}>
      <Shell
        onForgetToken={() => {
          saveToken(null);
          setToken(null);
        }}
      />
    </SocketContext.Provider>
  );
}
