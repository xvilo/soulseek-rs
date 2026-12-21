import { useState } from "react";
import { useSeek, useSocket } from "../store";

export function LoginScreen({ onForgetToken }: { onForgetToken: () => void }) {
  const socket = useSocket();
  const { state, capabilities } = useSeek();
  const [username, setUsername] = useState(state.settings?.account.username ?? "");
  const [password, setPassword] = useState("");
  const [remember, setRemember] = useState(true);
  const connecting = state.connection.type === "Connecting";
  const reason = state.connection.type === "Disconnected" ? state.connection.data.reason : null;

  return (
    <div className="centered">
      <form
        className="card narrow"
        onSubmit={(event) => {
          event.preventDefault();
          socket.login(username.trim(), password, remember);
          setPassword("");
        }}
      >
        <h1>Log in to Soulseek</h1>
        <p className="muted">
          seekd logs in for you. A new name creates an account.{" "}
          {capabilities.store && remember
            ? "seekd saves the login, encrypted, and logs in with it again after a restart."
            : "The password is kept only in seekd's memory."}
        </p>
        {state.logged_in_elsewhere && <p className="error">This account logged in somewhere else.</p>}
        {reason && <p className="error">{reason}</p>}
        <label>
          Username
          <input autoFocus autoComplete="username" value={username} onChange={(event) => setUsername(event.target.value)} />
        </label>
        <label>
          Password
          <input
            type="password"
            autoComplete="current-password"
            value={password}
            onChange={(event) => setPassword(event.target.value)}
          />
        </label>
        {capabilities.store && (
          <label className="check">
            <input type="checkbox" checked={remember} onChange={(event) => setRemember(event.target.checked)} />
            Remember on this server
          </label>
        )}
        <button className="primary" type="submit" disabled={connecting || !username.trim() || !password}>
          {connecting ? "Connecting…" : "Log in"}
        </button>
        <button type="button" className="link" onClick={onForgetToken}>
          Use a different seekd token
        </button>
      </form>
    </div>
  );
}
