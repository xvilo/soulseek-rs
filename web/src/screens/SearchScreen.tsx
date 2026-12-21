import { useEffect, useRef, useState } from "react";
import type { SearchTab } from "../api/types";
import { Icon, IconButton, IconLink } from "../components/Icon";
import { Link } from "../components/Link";
import { QualityChip } from "../components/QualityChip";
import { UserLink } from "../components/UserMenu";
import { fileName, formatSize, formatSpeed } from "../format";
import { navigate, type RouteOf } from "../router";
import { COLUMNS, type Filters, NO_FILTERS, resultRows, type Sort, type SortKey } from "../search";
import { useAppearanceColors, useLoggedIn, useSeek, useSocket } from "../store";
import { nameColor } from "../theme";

function Results({ tab, filters, sort, setSort }: { tab: SearchTab; filters: Filters; sort: Sort; setSort: (sort: Sort) => void }) {
  const socket = useSocket();
  const colors = useAppearanceColors();
  const rows = resultRows(tab.results, filters, sort);
  const shown = rows.filter((row) => row.kind === "file").length;

  const header = (key: SortKey, label: string) => (
    <button
      type="button"
      className={`sort${sort.key === key ? " active" : ""}`}
      onClick={() =>
        setSort(
          sort.key === key
            ? { key, descending: !sort.descending }
            : { key, descending: key === "size" || key === "quality" || key === "speed" || key === "slot" },
        )
      }
    >
      {label}
      {sort.key === key ? (sort.descending ? " ↓" : " ↑") : ""}
    </button>
  );

  return (
    <>
      <div className="summary">
        {shown === tab.results.length
          ? `${tab.results.length.toLocaleString()} files`
          : `${shown.toLocaleString()} of ${tab.results.length.toLocaleString()} files match the filters`}
      </div>
      <div className="results-head result-grid">
        <span>{header("file", "File")}</span>
        {COLUMNS.map(({ key, label }) => (
          <span key={key}>{header(key, label)}</span>
        ))}
        <span />
      </div>
      {rows.length === 0 ? (
        <div className="empty-state">
          <h2>{tab.results.length === 0 ? "Waiting for results" : "Nothing matches the filters"}</h2>
          <p>
            {tab.results.length === 0
              ? "Other users answer within a few seconds. Results keep arriving for a while."
              : "Loosen a filter to see more files."}
          </p>
        </div>
      ) : (
        <div className="results">
          {rows.map((row) => {
            switch (row.kind) {
              case "user":
                return (
                  <div key={`u${row.username}`} className="result-grid result-user">
                    <span className="cell-main">
                      <strong>
                        <UserLink username={row.username} style={{ color: nameColor(row.username, colors) }} />
                      </strong>
                      <span className="muted small">{row.files} files</span>
                    </span>
                    <span />
                    <span />
                    <span />
                    <span>
                      <span className={`dot ${row.slotFree ? "success" : "warning"}`} title={row.slotFree ? "Free slot" : "No free slot"} />
                    </span>
                    <span className="muted small">{row.queue}</span>
                    <span className="muted small">{formatSpeed(row.speed)}</span>
                    <span className="row-actions">
                      <IconLink name="folderOpen" label={`Browse ${row.username}`} to={{ page: "browse", user: row.username, folder: null }} />
                      <IconLink name="message" label={`Message ${row.username}`} to={{ page: "chat", user: row.username }} />
                    </span>
                  </div>
                );
              case "folder":
                return (
                  <div key={`f${row.username}\u0000${row.folder}`} className="result-folder">
                    <Icon name="folder" size={14} />
                    <span className="grow truncate muted">{row.folder}</span>
                    <span className="muted small">{row.files} files</span>
                    <button
                      type="button"
                      className="ghost small"
                      onClick={() => socket.send({ type: "DownloadFolder", data: { username: row.username, folder: row.folder } })}
                    >
                      Download folder
                    </button>
                  </div>
                );
              case "file": {
                const { result } = row;
                return (
                  <div key={`r${result.username}\u0000${result.file.path}`} className="result-grid result-file">
                    <span className="cell-main">
                      <Icon name="music" size={14} />
                      <span className="truncate">{fileName(result.file.path)}</span>
                    </span>
                    <span className="muted small">{formatSize(result.file.size)}</span>
                    <span>
                      <QualityChip file={result.file} />
                    </span>
                    <UserLink
                      username={result.username}
                      className="small truncate"
                      style={{ color: nameColor(result.username, colors) }}
                    />
                    <span>
                      <span className={`dot ${result.slot_free ? "success" : "warning"}`} />
                    </span>
                    <span className="muted small">{result.queue_length}</span>
                    <span className="muted small">{formatSpeed(result.avg_speed)}</span>
                    <span className="row-actions">
                      <IconButton
                        name="download"
                        label="Download"
                        onClick={() => socket.send({ type: "Download", data: { username: result.username, file: result.file } })}
                      />
                    </span>
                  </div>
                );
              }
            }
          })}
        </div>
      )}
    </>
  );
}

function FilterBar({ filters, onChange }: { filters: Filters; onChange: (filters: Filters) => void }) {
  const field = (key: "minBitrate" | "minSize" | "maxSize" | "types", label: string) => (
    <label className="filter">
      <span>{label}</span>
      <input value={filters[key]} onChange={(event) => onChange({ ...filters, [key]: event.target.value })} />
    </label>
  );
  return (
    <div className="filter-bar">
      {field("minBitrate", "Bitrate ≥")}
      {field("minSize", "Size ≥ (MB)")}
      {field("maxSize", "Size ≤ (MB)")}
      {field("types", "Types")}
      <label className="check">
        <input
          type="checkbox"
          checked={filters.freeSlotOnly}
          onChange={(event) => onChange({ ...filters, freeSlotOnly: event.target.checked })}
        />
        Free slot only
      </label>
    </div>
  );
}

/** Starts the search a link asks for, once, unless a tab already has it. */
function useSearchFromLink(query: string | null) {
  const socket = useSocket();
  const loggedIn = useLoggedIn();
  const handled = useRef<string | null>(null);
  useEffect(() => {
    if (query === null) {
      handled.current = null;
      return;
    }
    if (!loggedIn || handled.current === query) return;
    const open = socket.getSnapshot().state.searches.some((tab) => tab.query === query);
    if (!open && query.trim().length >= 3 && socket.search(query) === null) return;
    handled.current = query;
  }, [socket, loggedIn, query]);
}

export function SearchScreen({ route }: { route: RouteOf<"search"> }) {
  const { state } = useSeek();
  const socket = useSocket();
  const [showFilters, setShowFilters] = useState(false);
  const [views, setViews] = useState<Record<number, { filters: Filters; sort: Sort }>>({});
  useSearchFromLink(route.query);
  const tab = route.query === null ? state.searches.at(-1) : state.searches.findLast((t) => t.query === route.query);

  if (!tab && route.query !== null && route.query.trim().length >= 3) {
    return (
      <section className="screen">
        <div className="empty-state">
          <h2>Searching for “{route.query}”</h2>
        </div>
      </section>
    );
  }

  if (!tab) {
    return (
      <section className="screen">
        <div className="empty-state">
          <h2>Find music on Soulseek</h2>
          <p>Type in the search field at the top and press Enter. Results arrive as other users answer, grouped by user and folder.</p>
        </div>
      </section>
    );
  }

  const view = views[tab.id] ?? { filters: NO_FILTERS, sort: { key: "speed", descending: true } };
  const update = (next: Partial<typeof view>) => setViews({ ...views, [tab.id]: { ...view, ...next } });

  return (
    <section className="screen flush">
      <div className="tabs-row">
        {state.searches.map((search) => (
          <span key={search.id} className={`search-tab${search.id === tab.id ? " active" : ""}`}>
            <Link className="tab-label" to={{ page: "search", query: search.query }}>
              {search.query}
              <span className="count">{search.results.length}</span>
            </Link>
            <button
              type="button"
              className="tab-close"
              aria-label={`Close ${search.query}`}
              onClick={() => {
                if (search.id === tab.id) {
                  const next = state.searches.filter((t) => t.id !== search.id).at(-1);
                  navigate({ page: "search", query: next?.query ?? null }, { replace: true });
                }
                socket.closeSearch(search.id);
              }}
            >
              ×
            </button>
          </span>
        ))}
        <span className="grow" />
        <IconButton name="filter" label="Filters" active={showFilters} onClick={() => setShowFilters(!showFilters)} />
      </div>
      {showFilters && <FilterBar filters={view.filters} onChange={(filters) => update({ filters })} />}
      <Results tab={tab} filters={view.filters} sort={view.sort} setSort={(sort) => update({ sort })} />
    </section>
  );
}
