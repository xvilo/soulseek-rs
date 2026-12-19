import { useState } from "react";
import type { SearchResult, SearchTab } from "../api/types";
import { Icon, IconButton } from "../components/Icon";
import { QualityChip } from "../components/QualityChip";
import { effectiveBitrate, extensionOf, fileName, folderOf, formatSize, formatSpeed } from "../format";
import { useAppearanceColors, useNavigation, useSeek, useSocket, useUserActions } from "../store";
import { nameColor } from "../theme";

type SortKey = "file" | "size" | "quality" | "user" | "slot" | "queue" | "speed";

interface Sort {
  key: SortKey;
  descending: boolean;
}

interface Filters {
  minBitrate: string;
  minSize: string;
  maxSize: string;
  types: string;
  freeSlotOnly: boolean;
}

const NO_FILTERS: Filters = { minBitrate: "", minSize: "", maxSize: "", types: "", freeSlotOnly: false };
const MEGABYTE = 1024 * 1024;

const COLUMNS: { key: SortKey; label: string }[] = [
  { key: "size", label: "Size" },
  { key: "quality", label: "Quality" },
  { key: "user", label: "User" },
  { key: "slot", label: "Slot" },
  { key: "queue", label: "Queue" },
  { key: "speed", label: "Speed" },
];

type Row =
  | { kind: "user"; username: string; files: number; slotFree: boolean; speed: number; queue: number }
  | { kind: "folder"; username: string; folder: string; files: number }
  | { kind: "file"; result: SearchResult };

function number(text: string): number | null {
  const value = Number.parseInt(text.trim(), 10);
  return Number.isNaN(value) ? null : value;
}

function matches(result: SearchResult, filters: Filters): boolean {
  if (filters.freeSlotOnly && !result.slot_free) return false;
  const size = result.file.size;
  const minSize = number(filters.minSize);
  const maxSize = number(filters.maxSize);
  if (minSize !== null && size < minSize * MEGABYTE) return false;
  if (maxSize !== null && size > maxSize * MEGABYTE) return false;
  const minBitrate = number(filters.minBitrate);
  if (minBitrate !== null) {
    const attributes = result.file.attributes;
    const lossless = attributes.sample_rate !== null || attributes.bit_depth !== null;
    if (attributes.bitrate !== null ? attributes.bitrate < minBitrate : !lossless) return false;
  }
  const types = filters.types
    .split(/[\s,]+/)
    .map((part) => part.replace(/^\./, "").toLowerCase())
    .filter(Boolean);
  return types.length === 0 || types.includes(extensionOf(result.file.path));
}

function compare(a: SearchResult, b: SearchResult, key: SortKey): number {
  switch (key) {
    case "file":
      return fileName(a.file.path).toLowerCase().localeCompare(fileName(b.file.path).toLowerCase());
    case "size":
      return a.file.size - b.file.size;
    case "quality":
      return effectiveBitrate(a.file.attributes) - effectiveBitrate(b.file.attributes);
    case "user":
      return a.username.toLowerCase().localeCompare(b.username.toLowerCase());
    case "slot":
      return Number(a.slot_free) - Number(b.slot_free);
    case "queue":
      return a.queue_length - b.queue_length;
    case "speed":
      return a.avg_speed - b.avg_speed;
  }
}

/** Users and folders follow the order of their first file after sorting. */
function resultRows(results: SearchResult[], filters: Filters, sort: Sort): Row[] {
  const order = results.filter((result) => matches(result, filters));
  order.sort((a, b) => (sort.descending ? -1 : 1) * compare(a, b, sort.key));
  const users = new Map<string, { first: SearchResult; folders: Map<string, SearchResult[]> }>();
  for (const result of order) {
    let group = users.get(result.username);
    if (!group) {
      group = { first: result, folders: new Map() };
      users.set(result.username, group);
    }
    const folder = folderOf(result.file.path);
    const files = group.folders.get(folder);
    if (files) files.push(result);
    else group.folders.set(folder, [result]);
  }
  const rows: Row[] = [];
  for (const [username, group] of users) {
    rows.push({
      kind: "user",
      username,
      files: [...group.folders.values()].reduce((sum, files) => sum + files.length, 0),
      slotFree: group.first.slot_free,
      speed: group.first.avg_speed,
      queue: group.first.queue_length,
    });
    for (const [folder, files] of group.folders) {
      rows.push({ kind: "folder", username, folder, files: files.length });
      for (const result of files) rows.push({ kind: "file", result });
    }
  }
  return rows;
}

function Results({ tab, filters, sort, setSort }: { tab: SearchTab; filters: Filters; sort: Sort; setSort: (sort: Sort) => void }) {
  const socket = useSocket();
  const actions = useUserActions();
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
                      <strong style={{ color: nameColor(row.username, colors) }}>{row.username}</strong>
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
                      <IconButton name="folderOpen" label={`Browse ${row.username}`} onClick={() => actions.browse(row.username)} />
                      <IconButton name="message" label={`Message ${row.username}`} onClick={() => actions.message(row.username)} />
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
                    <span className="small truncate" style={{ color: nameColor(result.username, colors) }}>
                      {result.username}
                    </span>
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

export function SearchScreen() {
  const { state } = useSeek();
  const socket = useSocket();
  const { selectedSearch, selectSearch } = useNavigation();
  const [showFilters, setShowFilters] = useState(false);
  const [views, setViews] = useState<Record<number, { filters: Filters; sort: Sort }>>({});
  const tab = state.searches.find((t) => t.id === selectedSearch) ?? state.searches.at(-1);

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
            <button type="button" className="tab-label" onClick={() => selectSearch(search.id)}>
              {search.query}
              <span className="count">{search.results.length}</span>
            </button>
            <button type="button" className="tab-close" aria-label={`Close ${search.query}`} onClick={() => socket.closeSearch(search.id)}>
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
