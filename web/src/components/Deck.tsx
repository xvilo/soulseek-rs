import { useEffect, useRef, useState } from "react";
import type { AppState, Transfer } from "../api/types";
import { connectionText, connectionTone, fileName, formatSpeed, portText } from "../format";
import { pageRoute } from "../router";
import { useSeek } from "../store";
import { Link } from "./Link";

/** One sample a second, the last minute. */
const SAMPLES = 60;

interface Speeds {
  download: number;
  upload: number;
}

function speedsOf(state: AppState): Speeds {
  const speeds = { download: 0, upload: 0 };
  for (const transfer of Object.values(state.transfers)) {
    if (transfer?.state.type !== "InProgress") continue;
    if (transfer.direction === "Download") speeds.download += transfer.state.data.bytes_per_sec;
    else speeds.upload += transfer.state.data.bytes_per_sec;
  }
  return speeds;
}

/** The fastest running transfer, and how many others are running. */
function leading(state: AppState): [Transfer, number] | null {
  const running = Object.values(state.transfers).filter((t): t is Transfer => t?.state.type === "InProgress");
  if (running.length === 0) return null;
  const speed = (t: Transfer) => (t.state.type === "InProgress" ? t.state.data.bytes_per_sec : 0);
  const leader = running.reduce((best, t) => (speed(t) > speed(best) ? t : best));
  return [leader, running.length - 1];
}

function progress(transfer: Transfer): number {
  if (transfer.state.type === "Completed") return 1;
  if (transfer.file.size === 0) return 0;
  return Math.min(1, Math.max(0, transfer.bytes_done / transfer.file.size));
}

function useThroughput(state: AppState): { downloads: number[]; uploads: number[] } {
  const latest = useRef(state);
  useEffect(() => {
    latest.current = state;
  }, [state]);
  const [history, setHistory] = useState<Speeds[]>([]);
  useEffect(() => {
    const timer = setInterval(() => {
      setHistory((samples) => [...samples.slice(-(SAMPLES - 1)), speedsOf(latest.current)]);
    }, 1000);
    return () => clearInterval(timer);
  }, []);
  return { downloads: history.map((s) => s.download), uploads: history.map((s) => s.upload) };
}

/** The last minute as a filled line, scaled to its own peak. */
function Trace({ samples, color }: { samples: number[]; color: string }) {
  const width = 140;
  const height = 14;
  if (samples.length < 2) return <svg className="trace" width={width} height={height} />;
  const peak = Math.max(...samples);
  const step = width / (samples.length - 1);
  // A hairline stays visible when the speed is zero.
  const points = samples.map((sample, index) => {
    const y = height - 0.5 - (height - 1) * (peak === 0 ? 0 : sample / peak);
    return `${(index * step).toFixed(1)},${y.toFixed(1)}`;
  });
  return (
    <svg className="trace" width={width} height={height} viewBox={`0 0 ${width} ${height}`}>
      <polygon points={`0,${height} ${points.join(" ")} ${width},${height}`} style={{ fill: color, fillOpacity: 0.3 }} />
      <polyline points={points.join(" ")} style={{ fill: "none", stroke: color, strokeWidth: 1 }} />
    </svg>
  );
}

export function Deck() {
  const { state, link } = useSeek();
  const { downloads, uploads } = useThroughput(state);
  const speeds = speedsOf(state);
  // The list is capped, so positions shift; the reducer keeps each notice's
  // object, which identifies it until a resync.
  const [dismissed, setDismissed] = useState<object | null>(null);
  const latest = state.notices.filter((notice) => notice.level !== "Info").at(-1);
  const problem = latest && latest !== dismissed ? latest : undefined;
  const moving = leading(state);
  const tone = link === "open" ? connectionTone(state.connection) : "danger";

  return (
    <footer className="deck">
      <div className="deck-status">
        <span className="deck-connection">
          <span className={`dot ${tone}`} />
          {link === "open" ? connectionText(state.connection) : "seekd unreachable, retrying…"}
        </span>
        {state.logged_in_elsewhere && <span className="danger-text">Logged in elsewhere</span>}
        <span>{portText(state.port, state.port_check)}</span>
        <span className="wide-only">{state.shared ? `${state.shared[1].toLocaleString()} files shared` : "Shares not scanned"}</span>
        {problem && (
          <button type="button" className="deck-notice" onClick={() => setDismissed(problem)}>
            {problem.text}  ✕
          </button>
        )}
      </div>
      <span className="deck-speed">
        <span className="deck-rate">↓ {formatSpeed(speeds.download)}</span>
        <Trace samples={downloads} color="var(--accent)" />
      </span>
      <span className="deck-speed">
        <span className="deck-rate">↑ {formatSpeed(speeds.upload)}</span>
        <Trace samples={uploads} color="var(--upload)" />
      </span>
      <Link className="deck-moving" to={pageRoute("transfers")}>
        {moving ? (
          <>
            <span className="deck-file">{fileName(moving[0].file.path)}</span>
            <span className="deck-bar">
              <span
                className={moving[0].direction === "Upload" ? "upload" : ""}
                style={{ width: `${progress(moving[0]) * 100}%` }}
              />
            </span>
            {moving[1] > 0 && <span>+{moving[1]}</span>}
          </>
        ) : (
          "Nothing moving"
        )}
      </Link>
    </footer>
  );
}
