import { describe, expect, it } from "vitest";
import golden from "./fixtures/golden.json";
import { applyEvent, emptyState, MAX_CHAT_LINES, MAX_GAPS, startBrowse, startSearch } from "./reducer";
import type { AppState, Event } from "./types";

type Step =
  | { op: "event"; event: Event }
  | { op: "start_search"; id: number; query: string }
  | { op: "start_browse"; username: string };

describe("applyEvent", () => {
  it("builds the same state as the Rust reducer", () => {
    let state = emptyState();
    for (const step of golden.steps as Step[]) {
      if (step.op === "event") state = applyEvent(state, step.event);
      else if (step.op === "start_search") state = startSearch(state, step.id, step.query);
      else state = startBrowse(state, step.username);
    }
    expect(state).toEqual(golden.expected as unknown as AppState);
  });

  it("caps chat history", () => {
    let state = emptyState();
    for (let i = 0; i < MAX_CHAT_LINES + 5; i++) {
      state = applyEvent(state, {
        type: "RoomMessage",
        data: { room: "r", line: { username: "x", text: String(i), time: i, incoming: true } },
      });
    }
    const messages = state.rooms["r"]!.messages;
    expect(messages).toHaveLength(MAX_CHAT_LINES);
    expect(messages.at(-1)!.text).toBe(String(MAX_CHAT_LINES + 4));
  });

  it("puts restored history before new lines without counting it unread", () => {
    let state = applyEvent(emptyState(), {
      type: "RoomMessage",
      data: { room: "jazz", line: { username: "carol", text: "new", time: 20, incoming: true } },
    });
    state = applyEvent(state, {
      type: "HistoryRestored",
      data: {
        rooms: { jazz: [{ username: "carol", text: "old", time: 10, incoming: true }], quiet: [] },
        private_chats: { erin: [{ username: "erin", text: "hey", time: 5, incoming: true }] },
        gaps: [],
      },
    });
    expect(state.rooms["jazz"]!.messages.map((line) => line.text)).toEqual(["old", "new"]);
    expect(state.rooms["jazz"]!.unread).toBe(1);
    expect(state.rooms["quiet"]).toBeDefined();
    expect(state.private_chats["erin"]!.unread).toBe(0);
  });

  it("keeps gaps in order, once each, and capped", () => {
    const gap = (from: number) => ({ from, to: from + 1, reason: "DaemonDown" as const });
    let state = applyEvent(emptyState(), { type: "GapRecorded", data: gap(50) });
    state = applyEvent(state, { type: "GapRecorded", data: gap(10) });
    state = applyEvent(state, { type: "GapRecorded", data: gap(50) });
    expect(state.gaps.map((g) => g.from)).toEqual([10, 50]);
    for (let i = 0; i < MAX_GAPS; i++) state = applyEvent(state, { type: "GapRecorded", data: gap(100 + i) });
    expect(state.gaps).toHaveLength(MAX_GAPS);
    expect(state.gaps[0]!.from).toBe(100);
  });

  it("does not change the state it was given", () => {
    const before = emptyState();
    const frozen = JSON.stringify(before);
    applyEvent(before, { type: "LoggedInElsewhere" });
    expect(JSON.stringify(before)).toBe(frozen);
  });
});
