import { useEffect, useState } from "react";
import { type ConsentRequest, SCOPE_TEXT, type Scope, granted, initialChoices, safeRedirect, toggle } from "../oauth";
import { useSocket } from "../store";

type Loaded = { request: ConsentRequest } | { error: string } | null;

/** Where an MCP app's authorization request waits for someone with the
 * seekd access token to approve or deny it. */
export function ConsentScreen({ request: id }: { request: string }) {
  const socket = useSocket();
  const [loaded, setLoaded] = useState<Loaded>(null);
  const [choices, setChoices] = useState(() => initialChoices([]));
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);

  useEffect(() => {
    let current = true;
    void socket.consentRequest(id).then((result) => {
      if (!current) return;
      if ("error" in result) {
        setLoaded({ error: result.error });
      } else {
        setLoaded({ request: result });
        setChoices(initialChoices(result.scopes));
      }
    });
    return () => {
      current = false;
    };
  }, [socket, id]);

  const answer = (scopes: Scope[] | null) => {
    setBusy(true);
    setFailed(null);
    void socket.answerConsent(id, scopes).then((result) => {
      const target = "redirect" in result ? safeRedirect(result.redirect) : null;
      if (target) {
        window.location.assign(target);
        return;
      }
      setBusy(false);
      setFailed("error" in result ? result.error : "seekd sent back an address it shouldn't have.");
    });
  };

  if (loaded === null) return <div className="splash">Loading the request…</div>;

  if ("error" in loaded) {
    return (
      <div className="centered">
        <div className="card narrow">
          <h1>Connect an app</h1>
          <p className="error">{loaded.error}</p>
        </div>
      </div>
    );
  }

  const { client_name, redirect_host } = loaded.request;
  return (
    <div className="centered">
      <form
        className="card narrow consent"
        onSubmit={(event) => {
          event.preventDefault();
          answer(granted(choices));
        }}
      >
        <h1>Connect an app</h1>
        <p>
          <strong className="consent-name">{client_name}</strong> wants to use Seek through MCP.
        </p>
        <p className="muted">
          The app chose this name itself; Seek can't check it. Only approve an app you just connected. You'll go back to{" "}
          <code>{redirect_host}</code> afterwards.
        </p>
        <div className="consent-scopes">
          {choices.map((choice) => (
            <label key={choice.scope} className={`check${choice.requested ? "" : " muted"}`}>
              <input
                type="checkbox"
                checked={choice.checked}
                disabled={choice.disabled || busy}
                onChange={(event) => setChoices(toggle(choices, choice.scope, event.target.checked))}
              />
              <span>
                {SCOPE_TEXT[choice.scope].title}
                {choice.scope === "read" && " (always)"}
                {!choice.requested && " (not asked for)"}
                <small className="muted">{SCOPE_TEXT[choice.scope].detail}</small>
              </span>
            </label>
          ))}
        </div>
        {failed && <p className="error">{failed}</p>}
        <div className="toolbar">
          <button className="primary" type="submit" disabled={busy}>
            Approve
          </button>
          <button type="button" disabled={busy} onClick={() => answer(null)}>
            Deny
          </button>
        </div>
      </form>
    </div>
  );
}
