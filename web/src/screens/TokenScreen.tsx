import { useState } from "react";

export function TokenScreen({ rejected, onSubmit }: { rejected: boolean; onSubmit: (token: string) => void }) {
  const [token, setToken] = useState("");
  return (
    <div className="centered">
      <form
        className="card narrow"
        onSubmit={(event) => {
          event.preventDefault();
          if (token.trim()) onSubmit(token.trim());
        }}
      >
        <h1>Seek</h1>
        <p className="muted">
          Enter the token seekd was started with (<code>SEEK_TOKEN</code>). A seekd that made one up prints it at start
          and keeps it in <code>daemon.json</code> in its data folder.
        </p>
        {rejected && <p className="error">Couldn't connect to seekd. Check the token, or whether seekd is running.</p>}
        <label>
          Token
          <input
            type="password"
            autoFocus
            autoComplete="current-password"
            value={token}
            onChange={(event) => setToken(event.target.value)}
          />
        </label>
        <button className="primary" type="submit" disabled={!token.trim()}>
          Connect
        </button>
      </form>
    </div>
  );
}
