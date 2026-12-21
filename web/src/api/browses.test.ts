import { describe, expect, it } from "vitest";
import { BROWSE_SAFETY_TIMEOUT_MS, PendingBrowses } from "./browses";

describe("PendingBrowses", () => {
  it("makes a browse with no outcome overdue after the safety timeout", () => {
    const pending = new PendingBrowses();
    pending.started("bob", 0);
    pending.started("eve", 0);
    pending.finished("eve");

    expect(pending.overdue(60_000)).toEqual([]);
    expect(pending.overdue(BROWSE_SAFETY_TIMEOUT_MS)).toEqual(["bob"]);
    expect(pending.overdue(BROWSE_SAFETY_TIMEOUT_MS)).toEqual([]);
  });

  it("asks again after one reconnect and gives up after a second", () => {
    const pending = new PendingBrowses();
    pending.started("bob", 0);

    expect(pending.reconnected(["bob"], 100_000)).toEqual({ askAgain: ["bob"], giveUp: [] });
    expect(pending.overdue(BROWSE_SAFETY_TIMEOUT_MS)).toEqual([]);
    expect(pending.reconnected(["bob"], 100_000)).toEqual({ askAgain: [], giveUp: ["bob"] });
  });

  it("forgets a browse closed while the connection was down", () => {
    const pending = new PendingBrowses();
    pending.started("bob", 0);

    expect(pending.reconnected([], 0)).toEqual({ askAgain: [], giveUp: [] });
    expect(pending.overdue(BROWSE_SAFETY_TIMEOUT_MS)).toEqual([]);
  });
});
