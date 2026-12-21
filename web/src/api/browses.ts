// seekd sends a browse's outcome only over the connection that asked for
// it, so after a reconnect the browses still loading are asked for again,
// once, and any that never hear back stop waiting. Mirrors
// `slsk_model::pending_browses`.

/** A little over the engine's two-minute wait for a peer's answer. */
export const BROWSE_SAFETY_TIMEOUT_MS = 130_000;

export const NO_OUTCOME = "seekd never sent the outcome. Try again.";
export const LOST_AGAIN = "Lost the connection to seekd again while waiting for the list";

interface Pending {
  deadline: number;
  askedAgain: boolean;
}

export interface AfterReconnect {
  askAgain: string[];
  giveUp: string[];
}

export class PendingBrowses {
  private pending = new Map<string, Pending>();

  started(username: string, now: number) {
    this.pending.set(username, { deadline: now + BROWSE_SAFETY_TIMEOUT_MS, askedAgain: false });
  }

  finished(username: string) {
    this.pending.delete(username);
  }

  /** `loading` lists the browses the state still shows as loading, so one
   * closed meanwhile isn't asked for again. */
  reconnected(loading: string[], now: number): AfterReconnect {
    const after: AfterReconnect = { askAgain: [], giveUp: [] };
    for (const username of [...this.pending.keys()]) {
      if (!loading.includes(username)) this.pending.delete(username);
    }
    for (const [username, pending] of this.pending) {
      if (pending.askedAgain) {
        after.giveUp.push(username);
      } else {
        pending.askedAgain = true;
        pending.deadline = now + BROWSE_SAFETY_TIMEOUT_MS;
        after.askAgain.push(username);
      }
    }
    for (const username of after.giveUp) this.pending.delete(username);
    return after;
  }

  /** Takes out the browses whose deadline has passed. */
  overdue(now: number): string[] {
    const overdue = [...this.pending].filter(([, pending]) => pending.deadline <= now).map(([username]) => username);
    for (const username of overdue) this.pending.delete(username);
    return overdue;
  }
}
