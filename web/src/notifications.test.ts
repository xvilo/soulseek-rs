import { describe, expect, it } from "vitest";
import golden from "./api/fixtures/golden.json";
import { applyEvent, emptyState, startBrowse, startSearch } from "./api/reducer";
import type { Alert, AppState, Event } from "./api/types";
import { alertFor, MAX_BODY_CHARS, mentions, routeShows, targetUrl } from "./notifications";

type Step =
  | { op: "event"; event: Event }
  | { op: "start_search"; id: number; query: string }
  | { op: "start_browse"; username: string };

type Expected = { alert: Alert; path: string } | null;

function loggedIn(): AppState {
  return applyEvent(emptyState(), { type: "Connection", data: { type: "LoggedIn", data: { username: "Me", motd: "" } } });
}

describe("alertFor", () => {
  it("calls for the same alerts as the Rust model", () => {
    let state = emptyState();
    const steps = golden.steps as Step[];
    const expected = golden.alerts as Expected[];
    expect(expected).toHaveLength(steps.length);
    steps.forEach((step, index) => {
      let got: Expected = null;
      if (step.op === "event") {
        const alert = alertFor(state, step.event);
        got = alert && { alert, path: targetUrl(alert.target) };
        state = applyEvent(state, step.event);
      } else if (step.op === "start_search") state = startSearch(state, step.id, step.query);
      else state = startBrowse(state, step.username);
      expect(got, `step ${index}`).toEqual(expected[index]);
    });
  });

  it("ignores our own lines", () => {
    const alert = alertFor(loggedIn(), {
      type: "PrivateMessage",
      data: { username: "erin", line: { username: "Me", text: "hi", time: 0, incoming: false } },
    });
    expect(alert).toBeNull();
  });

  it("cuts long lines", () => {
    const alert = alertFor(loggedIn(), {
      type: "PrivateMessage",
      data: { username: "erin", line: { username: "erin", text: "x".repeat(300), time: 0, incoming: true } },
    });
    expect(Array.from(alert!.body)).toHaveLength(MAX_BODY_CHARS + 1);
  });
});

describe("mentions", () => {
  it("needs the whole name in any case", () => {
    expect(mentions("hey bob, look", "Bob")).toBe(true);
    expect(mentions("ask dj.bob!", "dj.bob")).toBe(true);
    expect(mentions("bob", "bob")).toBe(true);
    expect(mentions("bobby is here", "bob")).toBe(false);
    expect(mentions("ask jimbob", "bob")).toBe(false);
    expect(mentions("bob_2 said", "bob")).toBe(false);
    expect(mentions("ébob", "bob")).toBe(false);
    expect(mentions("anything", "")).toBe(false);
  });
});

describe("routeShows", () => {
  it("matches only the conversation or list the alert is about", () => {
    const chat = { type: "PrivateChat", data: "erin" } as const;
    expect(routeShows({ page: "chat", user: "erin" }, chat)).toBe(true);
    expect(routeShows({ page: "chat", user: "bob" }, chat)).toBe(false);
    expect(routeShows({ page: "rooms", room: "erin" }, chat)).toBe(false);
    const uploads = { type: "Transfers", data: { uploads: true } } as const;
    expect(routeShows({ page: "transfers", uploads: true, filter: "done" }, uploads)).toBe(true);
    expect(routeShows({ page: "transfers", uploads: false, filter: "all" }, uploads)).toBe(false);
    expect(routeShows(null, uploads)).toBe(false);
  });
});
