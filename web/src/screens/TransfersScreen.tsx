import type { Direction, Transfer, TransferState } from "../api/types";
import { IconButton, IconLink } from "../components/Icon";
import { Link } from "../components/Link";
import { UserLink } from "../components/UserMenu";
import { fileName, formatSizeOf, formatSpeed, transferStateText, transferTone } from "../format";
import type { RouteOf, TransferFilter } from "../router";
import { useAppearanceColors, useSeek, useSocket } from "../store";
import { nameColor } from "../theme";

const FILTERS: [TransferFilter, string][] = [
  ["all", "All"],
  ["active", "Active"],
  ["queued", "Queued"],
  ["done", "Done"],
  ["failed", "Failed"],
];

/** Paused and connecting transfers count as active: started, not finished. */
function matches(filter: TransferFilter, state: TransferState): boolean {
  switch (filter) {
    case "all":
      return true;
    case "active":
      return state.type === "Connecting" || state.type === "InProgress" || state.type === "Paused";
    case "queued":
      return state.type === "Queued";
    case "done":
      return state.type === "Completed";
    case "failed":
      return state.type === "Failed";
  }
}

function emptyMessage(direction: Direction, filter: TransferFilter): [string, string] {
  if (filter !== "all") return ["No transfers in this list", "Choose All to see every transfer."];
  return direction === "Download"
    ? ["Nothing downloading", "Download a file or folder from search results or a user's shares and it shows up here."]
    : ["Nobody is downloading from you", "When other users download from your shares, their transfers show up here."];
}

function speedOf(transfer: Transfer): number {
  return transfer.state.type === "InProgress" ? transfer.state.data.bytes_per_sec : 0;
}

/** Groups by username; transfers inside keep the order they were added in. */
function groups(transfers: Transfer[]): { username: string; transfers: Transfer[]; speed: number }[] {
  const byUser = new Map<string, Transfer[]>();
  for (const transfer of [...transfers].sort((a, b) => a.id - b.id)) {
    const list = byUser.get(transfer.username) ?? [];
    list.push(transfer);
    byUser.set(transfer.username, list);
  }
  return [...byUser.entries()]
    .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
    .map(([username, list]) => ({ username, transfers: list, speed: list.reduce((sum, t) => sum + speedOf(t), 0) }));
}

function progress(transfer: Transfer): number {
  if (transfer.state.type === "Completed") return 1;
  if (transfer.file.size === 0) return 0;
  return Math.min(1, Math.max(0, transfer.bytes_done / transfer.file.size));
}

function TransferRow({ transfer }: { transfer: Transfer }) {
  const socket = useSocket();
  const { type } = transfer.state;
  const tone = transferTone(transfer.state);
  const fraction = progress(transfer);
  const canPause = type === "Queued" || type === "Connecting" || type === "InProgress";
  return (
    <div className="transfer-row">
      <span className="truncate" title={transfer.file.path}>
        {fileName(transfer.file.path)}
      </span>
      <span className="transfer-progress">
        <span className={`bar tone-${tone}${transfer.direction === "Upload" ? " upload" : ""}`}>
          <span style={{ width: `${fraction * 100}%` }} />
        </span>
        <span className="muted small percent">{Math.round(fraction * 100)}%</span>
      </span>
      <span className="muted small">{formatSizeOf(transfer.bytes_done, transfer.file.size)}</span>
      <span className={`small truncate tone-text-${tone}`} title={transferStateText(transfer.state)}>
        {transferStateText(transfer.state)}
      </span>
      <span className="row-actions">
        {canPause && <IconButton name="pause" label="Pause" onClick={() => socket.send({ type: "PauseTransfer", data: transfer.id })} />}
        {type === "Paused" && (
          <IconButton name="play" label="Resume" onClick={() => socket.send({ type: "ResumeTransfer", data: transfer.id })} />
        )}
        {type === "Failed" && (
          <IconButton name="retry" label="Retry" onClick={() => socket.send({ type: "RetryTransfer", data: transfer.id })} />
        )}
        <IconButton name="close" label="Remove" onClick={() => socket.send({ type: "RemoveTransfer", data: transfer.id })} />
      </span>
    </div>
  );
}

export function TransfersScreen({ route }: { route: RouteOf<"transfers"> }) {
  const socket = useSocket();
  const colors = useAppearanceColors();
  const { state } = useSeek();
  const direction: Direction = route.uploads ? "Upload" : "Download";
  const { filter } = route;
  const all = Object.values(state.transfers).filter((t): t is Transfer => t !== undefined);
  const inDirection = all.filter((t) => t.direction === direction);
  const shown = inDirection.filter((t) => matches(filter, t.state));
  const count = (d: Direction) => all.filter((t) => t.direction === d).length;

  return (
    <section className="screen flush">
      <div className="transfers-toolbar">
        <div className="segmented">
          {(["Download", "Upload"] as const).map((d) => (
            <Link key={d} className={d === direction ? "active" : ""} to={{ ...route, uploads: d === "Upload" }}>
              {d}s <span className="count">{count(d)}</span>
            </Link>
          ))}
        </div>
        <div className="segmented">
          {FILTERS.map(([f, label]) => (
            <Link key={f} className={f === filter ? "active" : ""} to={{ ...route, filter: f }} replace>
              {label}
              {f !== "all" && <span className="count">{inDirection.filter((t) => matches(f, t.state)).length}</span>}
            </Link>
          ))}
        </div>
        <span className="grow" />
        <button type="button" onClick={() => socket.send({ type: "ClearFinishedTransfers" })}>
          Clear finished
        </button>
      </div>
      {shown.length === 0 ? (
        <div className="empty-state">
          <h2>{emptyMessage(direction, filter)[0]}</h2>
          <p>{emptyMessage(direction, filter)[1]}</p>
        </div>
      ) : (
        <div className="transfers">
          {groups(shown).map((group) => (
            <div key={group.username}>
              <div className="transfer-user">
                <strong>
                  <UserLink username={group.username} style={{ color: nameColor(group.username, colors) }} />
                </strong>
                <span className="muted small">{group.transfers.length === 1 ? "1 file" : `${group.transfers.length} files`}</span>
                <span className="grow" />
                {group.speed > 0 && <span className="muted small">{formatSpeed(group.speed)}</span>}
                <span className="row-actions">
                  <IconLink name="folderOpen" label={`Browse ${group.username}`} to={{ page: "browse", user: group.username, folder: null }} />
                  <IconLink name="message" label={`Message ${group.username}`} to={{ page: "chat", user: group.username }} />
                </span>
              </div>
              {group.transfers.map((transfer) => (
                <TransferRow key={transfer.id} transfer={transfer} />
              ))}
            </div>
          ))}
        </div>
      )}
    </section>
  );
}
