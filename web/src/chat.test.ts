import { describe, expect, it } from "vitest";
import type { ChatLine, Gap } from "./api/types";
import { carryEvicted, gapText, withGaps } from "./chat";

const line = (time: number): ChatLine => ({ username: "carol", text: String(time), time, incoming: true });
const gap = (from: number, to: number, reason: Gap["reason"] = "DaemonDown"): Gap => ({ from, to, reason });

describe("withGaps", () => {
  it("puts a gap between the lines around it", () => {
    const items = withGaps([line(1), line(5)], [gap(2, 4)]);
    expect(items.map((item) => item.kind)).toEqual(["line", "gap", "line"]);
  });

  it("leaves out gaps before the first line", () => {
    expect(withGaps([line(10)], [gap(2, 4)]).map((item) => item.kind)).toEqual(["line"]);
  });

  it("merges gaps with no line between them, also after the last line", () => {
    const items = withGaps([line(1)], [gap(2, 3, "ServerDisconnected"), gap(5, 9)]);
    expect(items).toEqual([
      { kind: "line", line: line(1) },
      { kind: "gap", from: 2, to: 9, reason: null },
    ]);
  });

  it("says why", () => {
    const format = (millis: number) => `t${millis}`;
    expect(gapText({ from: 1, to: 2, reason: "ServerDisconnected" }, format)).toBe(
      "Seek wasn't connected to the Soulseek server from t1 to t2; messages may be missing.",
    );
    expect(gapText({ from: 1, to: 2, reason: null }, format)).toBe(
      "Seek was offline from t1 to t2; messages may be missing.",
    );
  });
});

describe("carryEvicted", () => {
  const lines = (...times: number[]) => times.map(line);

  it("moves lines that fell off the front of the state to the end of the older ones", () => {
    expect(carryEvicted(lines(1, 2), lines(3, 4, 5), lines(5, 6, 7))).toEqual(lines(1, 2, 3, 4));
  });

  it("keeps the older lines when nothing fell off", () => {
    const older = lines(1, 2);
    const seen = lines(3, 4);
    expect(carryEvicted(older, seen, seen)).toBe(older);
    expect(carryEvicted(older, seen, lines(3, 4, 5))).toBe(older);
    expect(carryEvicted(older, seen, lines(3, 4).map((copy) => ({ ...copy })))).toBe(older);
    expect(carryEvicted(older, seen, lines(0, 3, 4)), "restored history went in front").toBe(older);
  });

  it("tells lines that share a time apart by what they say", () => {
    const at = (text: string): ChatLine => ({ username: "carol", text, time: 7, incoming: true });
    expect(carryEvicted([], [at("a"), at("b"), at("c")], [at("c"), at("d")])).toEqual([at("a"), at("b")]);
  });

  it("gives up when the state moved past every line it had", () => {
    expect(carryEvicted(lines(1), lines(3, 4), lines(8, 9))).toBeNull();
  });
});
