import { useEffect, useState } from "react";
import type { Pairing } from "../api/socket";
import { copyText } from "../clipboard";
import type { BrowsePermission, Notifications, Settings } from "../api/types";
import { browserNotifications, syncPush, turnOff, turnOn, type BrowserNotifications } from "../push";
import { Link } from "../components/Link";
import { formatDateTime, portReport } from "../format";
import type { Grant } from "../oauth";
import type { RouteOf } from "../router";
import { useSeek, useSocket } from "../store";
import { AppearanceSettings } from "./AppearanceSettings";

function optionalNumber(text: string): number | null {
  const value = Number.parseInt(text, 10);
  return Number.isFinite(value) && value > 0 ? value : null;
}

function parseRooms(text: string): string[] {
  return text
    .split("\n")
    .map((room) => room.trim())
    .filter(Boolean);
}

const NOTIFICATION_KINDS: [keyof Omit<Notifications, "terminal">, string][] = [
  ["private_messages", "Someone sends me a private message"],
  ["mentions", "Someone says my username in a room"],
  ["browses", "Someone browses my shares"],
  ["downloads", "My downloads finish or fail"],
  ["uploads", "Someone queues files from me"],
];

const BROWSER_STATUS: Record<BrowserNotifications, string> = {
  unsupported: "This browser can't show notifications.",
  insecure: "Browsers only allow notifications on https:// or http://localhost, so they can't be turned on here.",
  blocked: "This browser blocks notifications from Seek. Allow them in the site's settings.",
  off: "Notifications are off in this browser.",
  "tab-only": "Notifications show while a Seek tab is open.",
  on: "Notifications show in this browser, also when no Seek tab is open.",
};

/** Turns notifications on or off for this browser. Permission is only ever
 * asked for from the button. */
function BrowserNotificationsPanel({ hidden }: { hidden: boolean }) {
  const socket = useSocket();
  const [push, setPush] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const status = browserNotifications(push);

  useEffect(() => {
    let current = true;
    void syncPush(socket).then((on) => current && setPush(on));
    return () => {
      current = false;
    };
  }, [socket]);

  const on = status === "on" || status === "tab-only";
  return (
    <fieldset hidden={hidden} className="pair">
      <legend>Notifications in this browser</legend>
      <p className="muted">{problem ?? BROWSER_STATUS[status]}</p>
      {(on || status === "off") && (
        <button
          type="button"
          disabled={busy}
          onClick={() => {
            setBusy(true);
            setProblem(null);
            const done = on
              ? turnOff(socket).then(() => setPush(false))
              : turnOn(socket).then((result) => {
                  setPush(result.push);
                  setProblem(result.problem);
                });
            void done.finally(() => setBusy(false));
          }}
        >
          {on ? "Turn off notifications" : "Turn on notifications"}
        </button>
      )}
    </fieldset>
  );
}

function PortCheckRow() {
  const { state } = useSeek();
  const socket = useSocket();
  if (!state.port_check) return null;
  const { tone, headline, detail } = portReport(state.port, state.port_check);
  return (
    <div className="port-check">
      <div role="status">
        <span className={`dot ${tone}`} /> {headline}
        <p className="muted">{detail}</p>
      </div>
      <button
        type="button"
        disabled={state.port_check.type === "Checking"}
        onClick={() => socket.send({ type: "CheckPort" })}
      >
        Check again
      </button>
    </div>
  );
}

/** Edits everything but the appearance, which its own page saves as it
 * changes; a save keeps whatever appearance is current. */
function Editor({ initial, current, hidden }: { initial: Settings; current: Settings; hidden: boolean }) {
  const socket = useSocket();
  const [draft, setDraft] = useState<Settings>(initial);
  const [roomsText, setRoomsText] = useState(initial.chat.auto_join_rooms.join("\n"));
  const changed = JSON.stringify(draft) !== JSON.stringify(initial);
  const set = <K extends keyof Settings>(section: K, values: Partial<Settings[K]>) =>
    setDraft({ ...draft, [section]: { ...draft[section], ...values } });

  return (
    <form
      hidden={hidden}
      className="settings"
      onSubmit={(event) => {
        event.preventDefault();
        socket.send({ type: "UpdateSettings", data: { ...draft, appearance: current.appearance } });
      }}
    >
      <fieldset>
        <legend>Network</legend>
        <label>
          Server
          <input value={draft.network.server_host} onChange={(e) => set("network", { server_host: e.target.value })} />
        </label>
        <label>
          Server port
          <input
            type="number"
            value={draft.network.server_port}
            onChange={(e) => set("network", { server_port: Number(e.target.value) })}
          />
        </label>
        <label>
          Listening port
          <input
            type="number"
            value={draft.network.listen_port}
            onChange={(e) => set("network", { listen_port: Number(e.target.value) })}
          />
        </label>
        <label className="check">
          <input
            type="checkbox"
            checked={draft.network.port_mapping}
            onChange={(e) => set("network", { port_mapping: e.target.checked })}
          />
          Ask the router to forward the port (UPnP)
        </label>
        <PortCheckRow />
      </fieldset>

      <fieldset>
        <legend>Transfers</legend>
        <label>
          Upload slots
          <input
            type="number"
            min={0}
            value={draft.limits.upload_slots}
            onChange={(e) => set("limits", { upload_slots: Number(e.target.value) })}
          />
        </label>
        <label>
          Upload limit (KiB/s, empty for none)
          <input
            type="number"
            min={0}
            value={draft.limits.max_upload_kib_s ?? ""}
            onChange={(e) => set("limits", { max_upload_kib_s: optionalNumber(e.target.value) })}
          />
        </label>
        <label>
          Download limit (KiB/s, empty for none)
          <input
            type="number"
            min={0}
            value={draft.limits.max_download_kib_s ?? ""}
            onChange={(e) => set("limits", { max_download_kib_s: optionalNumber(e.target.value) })}
          />
        </label>
        <label>
          Queued files per user
          <input
            type="number"
            min={0}
            value={draft.limits.max_queued_files_per_user}
            onChange={(e) => set("limits", { max_queued_files_per_user: Number(e.target.value) })}
          />
        </label>
        <label className="check">
          <input
            type="checkbox"
            checked={draft.downloads.per_user_folders}
            onChange={(e) => set("downloads", { per_user_folders: e.target.checked })}
          />
          Put downloads in a folder per user
        </label>
      </fieldset>

      <fieldset>
        <legend>Shares</legend>
        <p className="muted">These folders are on the machine seekd runs on, so they can't be changed from here.</p>
        <dl className="paths">
          <dt>Downloads</dt>
          <dd>{draft.downloads.folder || "—"}</dd>
          <dt>Unfinished downloads</dt>
          <dd>{draft.downloads.incomplete_folder || "—"}</dd>
          <dt>Shared folders</dt>
          <dd>{draft.shares.folders.length ? draft.shares.folders.join("\n") : "None"}</dd>
        </dl>
        <label className="check">
          <input
            type="checkbox"
            checked={draft.shares.rescan_on_start}
            onChange={(e) => set("shares", { rescan_on_start: e.target.checked })}
          />
          Rescan shares when seekd starts
        </label>
        <label>
          Who may browse your shares
          <select
            value={draft.shares.browsable_by}
            onChange={(e) => set("shares", { browsable_by: e.target.value as BrowsePermission })}
          >
            <option value="everyone">Everyone</option>
            <option value="buddies">Buddies only</option>
            <option value="nobody">Nobody</option>
          </select>
        </label>
        <p className="muted">Others get an empty list. They can still find single files by searching and download those.</p>
        <button type="button" onClick={() => socket.send({ type: "RescanShares" })}>
          Rescan now
        </button>
      </fieldset>

      <fieldset>
        <legend>Notify me when</legend>
        {NOTIFICATION_KINDS.map(([key, label]) => (
          <label className="check" key={key}>
            <input
              type="checkbox"
              checked={draft.notifications[key]}
              onChange={(e) => set("notifications", { [key]: e.target.checked })}
            />
            {label}
          </label>
        ))}
        <p className="muted">These apply to every app attached to seekd.</p>
      </fieldset>

      <fieldset>
        <legend>Chat and profile</legend>
        <label>
          Rooms to join on login (one per line)
          <textarea
            rows={3}
            value={roomsText}
            onChange={(e) => {
              setRoomsText(e.target.value);
              set("chat", { auto_join_rooms: parseRooms(e.target.value) });
            }}
          />
        </label>
        <label>
          Profile description
          <textarea
            rows={4}
            value={draft.profile.description}
            onChange={(e) => set("profile", { description: e.target.value })}
          />
        </label>
      </fieldset>

      <div className="toolbar sticky">
        <button className="primary" type="submit" disabled={!changed}>
          Save
        </button>
        <button
          type="button"
          disabled={!changed}
          onClick={() => {
            setDraft(initial);
            setRoomsText(initial.chat.auto_join_rooms.join("\n"));
          }}
        >
          Undo changes
        </button>
      </div>
    </form>
  );
}

/** Shows a QR code a phone or another computer scans to attach to this
 * seekd. It holds the token, so it stays hidden until asked for. */
function PairDevice({ hidden }: { hidden: boolean }) {
  const socket = useSocket();
  const [pairing, setPairing] = useState<Pairing | null>(null);
  const [failed, setFailed] = useState(false);
  const [copied, setCopied] = useState(false);
  return (
    <fieldset hidden={hidden} className="pair">
      <legend>Pair a device</legend>
      <p className="muted">
        Scan the code with Seek Remote on a phone, or let the Seek desktop app find it on this screen. It carries the
        access token, so anyone who sees it can control Seek.
      </p>
      {pairing ? (
        <>
          {/* The SVG comes from seekd's own QR encoder. */}
          <div className="qr" dangerouslySetInnerHTML={{ __html: pairing.svg }} />
          <code className="pair-link">{pairing.link}</code>
          <div className="toolbar">
            <a className="button" href={pairing.link}>
              Open in Seek
            </a>
            <button
              type="button"
              onClick={() => {
                void copyText(pairing.link).then(setCopied);
              }}
            >
              {copied ? "Copied" : "Copy link"}
            </button>
            <button type="button" onClick={() => setPairing(null)}>
              Hide
            </button>
          </div>
          <p className="muted">Open in Seek needs the Seek desktop app on this computer.</p>
        </>
      ) : (
        <button
          type="button"
          onClick={() => {
            setFailed(false);
            setCopied(false);
            void socket.pairing().then((result) => {
              setPairing(result);
              setFailed(result === null);
            });
          }}
        >
          Show pairing code
        </button>
      )}
      {failed && <p className="muted">seekd couldn't make a pairing code.</p>}
    </fieldset>
  );
}

/** The MCP apps someone approved on the consent screen, each with a way to
 * cut it off. */
function ConnectedApps({ hidden }: { hidden: boolean }) {
  const socket = useSocket();
  const [grants, setGrants] = useState<Grant[] | null>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    if (hidden) return;
    let current = true;
    void socket.grants().then((result) => {
      if (!current) return;
      setGrants(result);
      setFailed(result === null);
    });
    return () => {
      current = false;
    };
  }, [socket, hidden]);

  const revoke = (grant: Grant) => {
    void socket.revokeGrant(grant.id).then((done) => {
      if (done) setGrants((list) => list?.filter((other) => other.id !== grant.id) ?? null);
      else setFailed(true);
    });
  };

  return (
    <fieldset hidden={hidden} className="pair">
      <legend>Connected apps</legend>
      <p className="muted">
        AI agents you let in through MCP at <code>{`${location.origin}/mcp`}</code>. Revoking one ends its access at
        once.
      </p>
      {grants === null && !failed && <p className="muted">Loading…</p>}
      {grants?.length === 0 && <p className="muted">No apps are connected.</p>}
      {grants && grants.length > 0 && (
        <ul className="grants">
          {grants.map((grant) => (
            <li key={grant.id}>
              <div className="grow">
                <strong>{grant.client_name}</strong>
                <div className="muted">
                  {grant.scopes.join(", ")} · approved {formatDateTime(grant.created_at)} ·{" "}
                  {grant.last_used_at ? `last used ${formatDateTime(grant.last_used_at)}` : "never used"}
                </div>
              </div>
              <button type="button" onClick={() => revoke(grant)}>
                Revoke
              </button>
            </li>
          ))}
        </ul>
      )}
      {failed && <p className="error">seekd couldn't list or revoke the connected apps.</p>}
    </fieldset>
  );
}

export function SettingsScreen({ route, onForgetToken }: { route: RouteOf<"settings">; onForgetToken: () => void }) {
  const socket = useSocket();
  const { state, capabilities } = useSeek();
  const page = route.tab;
  return (
    <section className="screen scroll">
      <div className="toolbar">
        <div className="segmented">
          <Link className={page === "general" ? "active" : ""} to={{ page: "settings", tab: "general" }}>
            General
          </Link>
          <Link className={page === "appearance" ? "active" : ""} to={{ page: "settings", tab: "appearance" }}>
            Appearance
          </Link>
        </div>
        <span className="grow muted">
          {state.connection.type === "LoggedIn" ? `Logged in as ${state.connection.data.username}` : ""}
        </span>
        <button
          title={capabilities.store ? "Also forgets the login seekd saved" : undefined}
          onClick={() => socket.send({ type: "Disconnect" })}
        >
          Log out of Soulseek
        </button>
        <button onClick={onForgetToken}>Disconnect from seekd</button>
      </div>
      {state.settings ? (
        <>
          {page === "appearance" && (
            <AppearanceSettings key={JSON.stringify(state.settings.appearance)} settings={state.settings} />
          )}
          {/* Stays mounted on the Appearance page so an unsaved draft survives. */}
          <Editor
            key={JSON.stringify({ ...state.settings, appearance: null })}
            initial={state.settings}
            current={state.settings}
            hidden={page !== "general"}
          />
          <BrowserNotificationsPanel hidden={page !== "general"} />
          <PairDevice hidden={page !== "general"} />
          {capabilities.mcp && <ConnectedApps hidden={page !== "general"} />}
        </>
      ) : (
        <p className="empty">Waiting for settings…</p>
      )}
    </section>
  );
}
