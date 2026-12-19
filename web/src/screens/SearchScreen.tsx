import { useState } from "react";
import type { SearchResult, SearchTab } from "../api/types";
import { UserActions } from "../components/UserMenu";
import { fileName, folderOf, formatBitrate, formatDuration, formatSize, formatSpeed } from "../format";
import { useSeek, useSocket } from "../store";

interface Group {
  username: string;
  folder: string;
  slotFree: boolean;
  speed: number;
  queue: number;
  results: SearchResult[];
}

function groupResults(results: SearchResult[], filter: string): Group[] {
  const needle = filter.trim().toLowerCase();
  const groups = new Map<string, Group>();
  for (const result of results) {
    if (needle && !`${result.username} ${result.file.path}`.toLowerCase().includes(needle)) continue;
    const folder = folderOf(result.file.path);
    const key = `${result.username}\u0000${folder}`;
    let group = groups.get(key);
    if (!group) {
      group = {
        username: result.username,
        folder,
        slotFree: result.slot_free,
        speed: result.avg_speed,
        queue: result.queue_length,
        results: [],
      };
      groups.set(key, group);
    }
    group.results.push(result);
  }
  return [...groups.values()].sort(
    (a, b) => Number(b.slotFree) - Number(a.slotFree) || b.speed - a.speed || a.queue - b.queue,
  );
}

function Results({ tab }: { tab: SearchTab }) {
  const socket = useSocket();
  const [filter, setFilter] = useState("");
  const groups = groupResults(tab.results, filter);

  return (
    <>
      <div className="toolbar">
        <input placeholder="Filter results" value={filter} onChange={(event) => setFilter(event.target.value)} />
        <span className="muted">
          {tab.results.length.toLocaleString()} files from {new Set(tab.results.map((r) => r.username)).size} users
        </span>
      </div>
      {tab.results.length === 0 && <p className="empty">Waiting for results…</p>}
      <div className="table-scroll">
        <table className="table">
          <thead>
            <tr>
              <th>File</th>
              <th className="num">Size</th>
              <th className="num">Bitrate</th>
              <th className="num">Length</th>
              <th />
            </tr>
          </thead>
          {groups.map((group) => (
            <tbody key={`${group.username}/${group.folder}`}>
              <tr className="group-row">
                <td colSpan={4}>
                  <strong>{group.username}</strong>
                  <span className={`pill ${group.slotFree ? "success" : "warning"}`}>
                    {group.slotFree ? "free slot" : `queue ${group.queue}`}
                  </span>
                  <span className="muted">{formatSpeed(group.speed)}</span>
                  <div className="path">{group.folder}</div>
                </td>
                <td className="actions">
                  <button
                    onClick={() =>
                      socket.send({ type: "DownloadFolder", data: { username: group.username, folder: group.folder } })
                    }
                  >
                    Download folder
                  </button>
                  <UserActions username={group.username} />
                </td>
              </tr>
              {group.results.map((result) => (
                <tr key={result.file.path}>
                  <td className="file">{fileName(result.file.path)}</td>
                  <td className="num">{formatSize(result.file.size)}</td>
                  <td className="num">{formatBitrate(result.file.attributes)}</td>
                  <td className="num">{formatDuration(result.file.attributes.duration_secs)}</td>
                  <td className="actions">
                    <button
                      onClick={() => socket.send({ type: "Download", data: { username: result.username, file: result.file } })}
                    >
                      Download
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          ))}
        </table>
      </div>
    </>
  );
}

export function SearchScreen() {
  const socket = useSocket();
  const { state } = useSeek();
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState<number | null>(null);
  const tab = state.searches.find((t) => t.id === selected) ?? state.searches.at(-1);

  return (
    <section className="screen">
      <form
        className="toolbar"
        onSubmit={(event) => {
          event.preventDefault();
          if (query.trim().length < 3) return;
          const id = socket.search(query.trim());
          if (id === null) return;
          setSelected(id);
          setQuery("");
        }}
      >
        <input
          className="grow"
          autoFocus
          placeholder="Search the network (three letters or more)"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
        />
        <button className="primary" type="submit" disabled={query.trim().length < 3}>
          Search
        </button>
      </form>
      {state.searches.length > 0 && (
        <div className="tabs">
          {state.searches.map((search) => (
            <div key={search.id} className={`tab${search.id === tab?.id ? " active" : ""}`}>
              <button className="tab-label" onClick={() => setSelected(search.id)}>
                {search.query} <span className="muted">{search.results.length}</span>
              </button>
              <button className="tab-close" aria-label={`Close ${search.query}`} onClick={() => socket.closeSearch(search.id)}>
                ×
              </button>
            </div>
          ))}
        </div>
      )}
      {tab ? <Results key={tab.id} tab={tab} /> : <p className="empty">Search for an artist, album or file name.</p>}
    </section>
  );
}
