import { useState } from "react";
import type { Direction, Transfer } from "../api/types";
import { UserActions } from "../components/UserMenu";
import { fileName, formatSize, transferStateText } from "../format";
import { useSeek, useSocket } from "../store";

function group(transfers: Transfer[]): [string, Transfer[]][] {
  const groups = new Map<string, Transfer[]>();
  for (const transfer of transfers) {
    const list = groups.get(transfer.username) ?? [];
    list.push(transfer);
    groups.set(transfer.username, list);
  }
  return [...groups.entries()];
}

function TransferRow({ transfer }: { transfer: Transfer }) {
  const socket = useSocket();
  const progress = transfer.file.size > 0 ? Math.min(1, transfer.bytes_done / transfer.file.size) : 0;
  const { type } = transfer.state;
  const active = type === "Queued" || type === "Connecting" || type === "InProgress";
  return (
    <tr>
      <td className="file" title={transfer.file.path}>
        {fileName(transfer.file.path)}
      </td>
      <td className="progress-cell">
        <div className={`progress ${type.toLowerCase()}`}>
          <div style={{ width: `${progress * 100}%` }} />
        </div>
      </td>
      <td className="num">
        {formatSize(transfer.bytes_done)} / {formatSize(transfer.file.size)}
      </td>
      <td className={type === "Failed" ? "error" : ""}>{transferStateText(transfer.state)}</td>
      <td className="actions">
        {active && <button onClick={() => socket.send({ type: "PauseTransfer", data: transfer.id })}>Pause</button>}
        {type === "Paused" && (
          <button onClick={() => socket.send({ type: "ResumeTransfer", data: transfer.id })}>Resume</button>
        )}
        {type === "Failed" && (
          <button onClick={() => socket.send({ type: "RetryTransfer", data: transfer.id })}>Retry</button>
        )}
        <button onClick={() => socket.send({ type: "RemoveTransfer", data: transfer.id })}>Remove</button>
      </td>
    </tr>
  );
}

export function TransfersScreen() {
  const socket = useSocket();
  const { state } = useSeek();
  const [direction, setDirection] = useState<Direction>("Download");
  const all = Object.values(state.transfers).filter((t): t is Transfer => t !== undefined);
  const shown = all.filter((t) => t.direction === direction).sort((a, b) => a.id - b.id);
  const count = (d: Direction) => all.filter((t) => t.direction === d).length;

  return (
    <section className="screen">
      <div className="toolbar">
        <div className="segmented">
          {(["Download", "Upload"] as const).map((d) => (
            <button key={d} className={d === direction ? "active" : ""} onClick={() => setDirection(d)}>
              {d}s <span className="muted">{count(d)}</span>
            </button>
          ))}
        </div>
        <span className="spacer" />
        <button onClick={() => socket.send({ type: "ClearFinishedTransfers" })}>Clear finished</button>
      </div>
      {shown.length === 0 && (
        <p className="empty">{direction === "Download" ? "Nothing downloading." : "Nobody is downloading from you."}</p>
      )}
      <div className="table-scroll">
        <table className="table">
          {group(shown).map(([username, transfers]) => (
            <tbody key={username}>
              <tr className="group-row">
                <td colSpan={4}>
                  <strong>{username}</strong> <span className="muted">{transfers.length} files</span>
                </td>
                <td className="actions">
                  <UserActions username={username} />
                </td>
              </tr>
              {transfers.map((transfer) => (
                <TransferRow key={transfer.id} transfer={transfer} />
              ))}
            </tbody>
          ))}
        </table>
      </div>
    </section>
  );
}
