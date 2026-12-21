import { useEffect, useMemo, useState } from "react";
import { SeekSocket, saveToken, savedToken } from "./api/socket";
import { Shell } from "./components/Shell";
import { showAlert, syncPush } from "./push";
import { useRoute } from "./router";
import { ConsentScreen } from "./screens/ConsentScreen";
import { TokenScreen } from "./screens/TokenScreen";
import { SocketContext } from "./store";

export function App() {
  const [token, setToken] = useState<string | null>(savedToken);
  const [rejected, setRejected] = useState(false);
  const route = useRoute();

  const socket = useMemo(() => (token ? new SeekSocket(token) : null), [token]);

  useEffect(() => {
    if (!socket) return;
    socket.start();
    void syncPush(socket);
    const stopAlerts = socket.onAlert((alert) => void showAlert(alert));
    const stop = socket.subscribe(() => {
      if (socket.getSnapshot().link === "rejected") {
        saveToken(null);
        setRejected(true);
        setToken(null);
      }
    });
    return () => {
      stop();
      stopAlerts();
      socket.close();
    };
  }, [socket]);

  if (route === null) {
    return <div className="splash">There's no page here.</div>;
  }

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

  if (route.page === "consent") {
    return (
      <SocketContext.Provider value={socket}>
        <ConsentScreen request={route.request} />
      </SocketContext.Provider>
    );
  }

  return (
    <SocketContext.Provider value={socket}>
      <Shell
        route={route}
        onForgetToken={() => {
          saveToken(null);
          setToken(null);
        }}
      />
    </SocketContext.Provider>
  );
}
