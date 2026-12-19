import { useState } from "react";
import type { SharedFolder } from "../api/types";
import { QualityChip } from "../components/QualityChip";
import { formatDuration, formatSize } from "../format";
import { useSeek, useSocket } from "../store";

function Listing({ username, folders }: { username: string; folders: SharedFolder[] }) {
  const socket = useSocket();
  const [filter, setFilter] = useState("");
  const sorted = [...folders].sort((a, b) => a.path.localeCompare(b.path));
  const needle = filter.trim().toLowerCase();
  const visible = sorted.filter((folder) => !needle || folder.path.toLowerCase().includes(needle));
  const [selected, setSelected] = useState<string | null>(null);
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
                <button className="folder" style={{ paddingLeft: `${0.5 + depth * 0.75}rem` }} onClick={() => setSelected(f.path)}>
                  {f.path.slice(f.path.lastIndexOf("\\") + 1) || f.path}
                  <span className="muted"> {f.files.length || ""}</span>
                </button>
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

export function BrowseScreen() {
  const socket = useSocket();
  const { state } = useSeek();
  const [name, setName] = useState("");
  const [selected, setSelected] = useState<string | null>(null);
  const users = Object.keys(state.browses);
  const current = selected && state.browses[selected] ? selected : users.at(-1);
  const browse = current ? state.browses[current] : undefined;

  return (
    <section className="screen">
      <form
        className="toolbar"
        onSubmit={(event) => {
          event.preventDefault();
          if (!name.trim()) return;
          if (!socket.browse(name.trim())) return;
          setSelected(name.trim());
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
              <button className="tab-label" onClick={() => setSelected(user)}>
                {user}
              </button>
              <button className="tab-close" aria-label={`Close ${user}`} onClick={() => socket.closeBrowse(user)}>
                ×
              </button>
            </div>
          ))}
        </div>
      )}
      {!current || !browse ? (
        <p className="empty">Type a username to see what they share.</p>
      ) : browse.type === "Loading" ? (
        <p className="empty">Asking {current} for their file list…</p>
      ) : browse.type === "Failed" ? (
        <p className="empty error">{browse.data}</p>
      ) : (
        <Listing key={current} username={current} folders={browse.data} />
      )}
    </section>
  );
}
