import { useEffect, useRef, useState } from "react";
import type { SharedFolder } from "../api/types";
import { Link } from "../components/Link";
import { QualityChip } from "../components/QualityChip";
import { UserLink } from "../components/UserMenu";
import { formatDuration, formatSize } from "../format";
import { navigate, type RouteOf } from "../router";
import { useLoggedIn, useSeek, useSocket } from "../store";

function Listing({ username, folders, selected }: { username: string; folders: SharedFolder[]; selected: string | null }) {
  const socket = useSocket();
  const [filter, setFilter] = useState("");
  const sorted = [...folders].sort((a, b) => a.path.localeCompare(b.path));
  const needle = filter.trim().toLowerCase();
  const visible = sorted.filter((folder) => !needle || folder.path.toLowerCase().includes(needle));
  const folder = visible.find((f) => f.path === selected) ?? visible[0];

  return (
    <div className="browse">
      <div className="pane">
        <div className="toolbar">
          <input className="grow" placeholder="Filter folders" value={filter} onChange={(e) => setFilter(e.target.value)} />
        </div>
        <ul className="list scroll folders">
          {visible.map((f) => {
            const depth = f.path.split("\\").length - 1;
            return (
              <li key={f.path} className={f.path === folder?.path ? "active" : ""}>
                <Link
                  className="folder"
                  style={{ paddingLeft: `${0.5 + depth * 0.75}rem` }}
                  to={{ page: "browse", user: username, folder: f.path }}
                  replace
                >
                  {f.path.slice(f.path.lastIndexOf("\\") + 1) || f.path}
                  <span className="muted"> {f.files.length || ""}</span>
                </Link>
              </li>
            );
          })}
        </ul>
      </div>
      {folder && (
        <div className="pane">
          <div className="toolbar">
            <span className="path grow">{folder.path}</span>
            <button onClick={() => socket.send({ type: "DownloadFolder", data: { username, folder: folder.path } })}>
              Download folder
            </button>
          </div>
          <div className="table-scroll">
            <table className="table">
              <tbody>
                {folder.files.map((file) => (
                  <tr key={file.name}>
                    <td className="file">{file.name}</td>
                    <td className="num">{formatSize(file.size)}</td>
                    <td>
                      <QualityChip file={{ path: file.name, size: file.size, attributes: file.attributes }} />
                    </td>
                    <td className="num">{formatDuration(file.attributes.duration_secs)}</td>
                    <td className="actions">
                      <button
                        onClick={() =>
                          socket.send({
                            type: "Download",
                            data: {
                              username,
                              file: { path: `${folder.path}\\${file.name}`, size: file.size, attributes: file.attributes },
                            },
                          })
                        }
                      >
                        Download
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      )}
    </div>
  );
}

/** Asks for the shares a link opens, once per visit, unless they're here. */
function useBrowseFromLink(user: string | null) {
  const socket = useSocket();
  const loggedIn = useLoggedIn();
  const handled = useRef<string | null>(null);
  useEffect(() => {
    if (user === null) {
      handled.current = null;
      return;
    }
    if (!loggedIn || handled.current === user) return;
    if (!socket.getSnapshot().state.browses[user] && !socket.browse(user)) return;
    handled.current = user;
  }, [socket, loggedIn, user]);
}

export function BrowseScreen({ route }: { route: RouteOf<"browse"> }) {
  const socket = useSocket();
  const { state } = useSeek();
  const [name, setName] = useState("");
  const users = Object.keys(state.browses);
  useBrowseFromLink(route.user);
  const current = route.user ?? users.at(-1);
  const browse = current ? state.browses[current] : undefined;

  return (
    <section className="screen">
      <form
        className="toolbar"
        onSubmit={(event) => {
          event.preventDefault();
          if (!name.trim()) return;
          if (!socket.browse(name.trim())) return;
          navigate({ page: "browse", user: name.trim(), folder: null });
          setName("");
        }}
      >
        <input className="grow" placeholder="Browse a user's shares" value={name} onChange={(e) => setName(e.target.value)} />
        <button className="primary" type="submit" disabled={!name.trim()}>
          Browse
        </button>
      </form>
      {users.length > 0 && (
        <div className="tabs">
          {users.map((user) => (
            <div key={user} className={`tab${user === current ? " active" : ""}`}>
              <Link className="tab-label" to={{ page: "browse", user, folder: null }}>
                {user}
              </Link>
              <button
                className="tab-close"
                aria-label={`Close ${user}`}
                onClick={() => {
                  if (user === current) {
                    const next = users.filter((u) => u !== user).at(-1) ?? null;
                    navigate({ page: "browse", user: next, folder: null }, { replace: true });
                  }
                  socket.closeBrowse(user);
                }}
              >
                ×
              </button>
            </div>
          ))}
        </div>
      )}
      {!current || !browse ? (
        <p className="empty">Type a username to see what they share.</p>
      ) : browse.type === "Loading" ? (
        <p className="empty">
          Asking <UserLink username={current} /> for their file list…
        </p>
      ) : browse.type === "Failed" ? (
        <div className="empty">
          <p className="error">{browse.data}</p>
          <button onClick={() => socket.browse(current)}>Try again</button>
        </div>
      ) : (
        <Listing key={current} username={current} folders={browse.data} selected={route.user === current ? route.folder : null} />
      )}
    </section>
  );
}
