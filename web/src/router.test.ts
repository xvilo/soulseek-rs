import { describe, expect, it } from "vitest";
import { formatRoute, isReserved, pageRoute, parseRoute, type Route } from "./router";

/** Parses a URL the way the browser hands it over: an already normalized path. */
function parse(url: string): Route | null {
  const parsed = new URL(url, "http://seek.test");
  return parseRoute(parsed.pathname, parsed.search);
}

function roundTrip(route: Route): Route | null {
  return parse(formatRoute(route));
}

const AWKWARD_NAMES = [
  "plain",
  "with space",
  "slash/in/name",
  "back\\slash",
  "hash#tag",
  "question?mark",
  "100%",
  "%2F",
  "plus+sign",
  "amp&er=sand",
  "Ünïcødé 名前",
  "emoji 🎧",
  ".",
  "..",
  "...",
  ".hidden",
  "trailing.",
  " padded ",
];

describe("parseRoute", () => {
  it("reads every page's bare path", () => {
    expect(parse("/search")).toEqual({ page: "search", query: null });
    expect(parse("/transfers")).toEqual({ page: "transfers", uploads: false, filter: "all" });
    expect(parse("/rooms")).toEqual({ page: "rooms", room: null });
    expect(parse("/chat")).toEqual({ page: "chat", user: null });
    expect(parse("/browse")).toEqual({ page: "browse", user: null, folder: null });
    expect(parse("/users")).toEqual({ page: "users", user: null });
    expect(parse("/settings")).toEqual({ page: "settings", tab: "general" });
  });

  it("reads the sub-views", () => {
    expect(parse("/search?q=boards+of+canada")).toEqual({ page: "search", query: "boards of canada" });
    expect(parse("/transfers/uploads?filter=failed")).toEqual({ page: "transfers", uploads: true, filter: "failed" });
    expect(parse("/transfers/downloads")).toEqual({ page: "transfers", uploads: false, filter: "all" });
    expect(parse("/rooms/nicotine")).toEqual({ page: "rooms", room: "nicotine" });
    expect(parse("/chat/alice")).toEqual({ page: "chat", user: "alice" });
    expect(parse("/browse/alice?folder=Music%5CAlbum")).toEqual({ page: "browse", user: "alice", folder: "Music\\Album" });
    expect(parse("/users/alice")).toEqual({ page: "users", user: "alice" });
    expect(parse("/settings/appearance")).toEqual({ page: "settings", tab: "appearance" });
    expect(parse("/settings/general")).toEqual({ page: "settings", tab: "general" });
  });

  it("ignores a trailing slash", () => {
    expect(parse("/rooms/")).toEqual({ page: "rooms", room: null });
    expect(parse("/chat/alice/")).toEqual({ page: "chat", user: "alice" });
  });

  it("falls back to the default for an unknown transfer filter", () => {
    expect(parse("/transfers?filter=bogus")).toEqual({ page: "transfers", uploads: false, filter: "all" });
  });

  it("treats an empty query or name as none", () => {
    expect(parse("/search?q=")).toEqual({ page: "search", query: null });
    expect(parse("/browse?user=")).toEqual({ page: "browse", user: null, folder: null });
  });

  it("drops a folder without a user", () => {
    expect(parse("/browse?folder=Music")).toEqual({ page: "browse", user: null, folder: null });
  });

  it("knows nothing about unknown paths", () => {
    for (const url of ["/", "/nope", "/search/extra", "/transfers/sideways", "/rooms/a/b", "/settings/secret", "/settings/appearance/x"]) {
      expect(parse(url), url).toBeNull();
    }
  });

  it("rejects a malformed escape instead of throwing", () => {
    expect(parseRoute("/chat/%E0%A4%A", "")).toBeNull();
  });
});

describe("formatRoute", () => {
  it("keeps default views short", () => {
    expect(formatRoute(pageRoute("transfers"))).toBe("/transfers");
    expect(formatRoute(pageRoute("settings"))).toBe("/settings");
    expect(formatRoute(pageRoute("browse"))).toBe("/browse");
    expect(formatRoute({ page: "transfers", uploads: true, filter: "active" })).toBe("/transfers/uploads?filter=active");
  });

  it("escapes characters that would end the path segment", () => {
    expect(formatRoute({ page: "chat", user: "a/b#c?d" })).toBe("/chat/a%2Fb%23c%3Fd");
    expect(formatRoute({ page: "rooms", room: "with space" })).toBe("/rooms/with%20space");
  });

  it("puts names browsers would collapse into the query", () => {
    expect(formatRoute({ page: "users", user: ".." })).toBe("/users?user=..");
    expect(formatRoute({ page: "rooms", room: "." })).toBe("/rooms?room=.");
    expect(formatRoute({ page: "browse", user: "..", folder: "a" })).toBe("/browse?user=..&folder=a");
  });

  it("leaves out the folder when no user is browsed", () => {
    expect(formatRoute({ page: "browse", user: null, folder: "Music" })).toBe("/browse");
  });
});

describe("round trips", () => {
  it("bring back every name in a path", () => {
    for (const name of AWKWARD_NAMES) {
      expect(roundTrip({ page: "rooms", room: name }), name).toEqual({ page: "rooms", room: name });
      expect(roundTrip({ page: "chat", user: name }), name).toEqual({ page: "chat", user: name });
      expect(roundTrip({ page: "users", user: name }), name).toEqual({ page: "users", user: name });
      expect(roundTrip({ page: "search", query: name }), name).toEqual({ page: "search", query: name });
    }
  });

  it("bring back a browsed folder", () => {
    for (const name of AWKWARD_NAMES) {
      const route: Route = { page: "browse", user: name, folder: `@@share\\${name}\\Disc 1` };
      expect(roundTrip(route), name).toEqual(route);
    }
  });

  it("bring back every transfer view and settings tab", () => {
    for (const uploads of [false, true]) {
      for (const filter of ["all", "active", "queued", "done", "failed"] as const) {
        const route: Route = { page: "transfers", uploads, filter };
        expect(roundTrip(route)).toEqual(route);
      }
    }
    for (const tab of ["general", "appearance"] as const) {
      expect(roundTrip({ page: "settings", tab })).toEqual({ page: "settings", tab });
    }
  });
});

describe("the consent page", () => {
  it("is the one page under /oauth, and needs a request", () => {
    expect(parse("/oauth/consent?request=abc-_123")).toEqual({ page: "consent", request: "abc-_123" });
    expect(roundTrip({ page: "consent", request: "a+b/c=" })).toEqual({ page: "consent", request: "a+b/c=" });
    expect(parse("/oauth/consent")).toBeNull();
    expect(parse("/oauth/authorize?request=abc")).toBeNull();
    expect(parse("/oauth/consent/extra?request=abc")).toBeNull();
  });
});

describe("isReserved", () => {
  it("covers the paths seekd serves itself", () => {
    for (const path of ["/api", "/api/ws", "/oauth/consent", "/oauth", "/mcp", "/healthz", "/readyz"]) {
      expect(isReserved(path), path).toBe(true);
    }
  });

  it("doesn't cover pages that only share a prefix", () => {
    for (const path of ["/apis", "/mcpx", "/oauthorize", "/search", "/rooms/api"]) {
      expect(isReserved(path), path).toBe(false);
    }
  });
});
