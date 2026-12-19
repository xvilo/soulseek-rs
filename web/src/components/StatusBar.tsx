import { connectionText, portText } from "../format";
import { useSeek } from "../store";

export function StatusBar() {
  const { state, link } = useSeek();
  const tone =
    link !== "open" ? "danger" : state.connection.type === "LoggedIn" ? "success" : "warning";
  return (
    <header className="status-bar">
      <span className={`dot ${tone}`} />
      <span>{link === "open" ? connectionText(state.connection) : "seekd unreachable, retrying…"}</span>
      {state.logged_in_elsewhere && <span className="pill danger">Logged in elsewhere</span>}
      <span className="spacer" />
      <span className="muted">{portText(state.port)}</span>
      {state.shared && (
        <span className="muted">
          Sharing {state.shared[1].toLocaleString()} files in {state.shared[0].toLocaleString()} folders
        </span>
      )}
    </header>
  );
}
