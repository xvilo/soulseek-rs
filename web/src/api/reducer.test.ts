import { describe, expect, it } from "vitest";
import golden from "./fixtures/golden.json";
import { applyEvent, emptyState, MAX_CHAT_LINES, startBrowse, startSearch } from "./reducer";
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

  it("does not change the state it was given", () => {
    const before = emptyState();
    const frozen = JSON.stringify(before);
    applyEvent(before, { type: "LoggedInElsewhere" });
    expect(JSON.stringify(before)).toBe(frozen);
  });
});
