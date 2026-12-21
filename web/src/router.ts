import { useSyncExternalStore } from "react";

export type TransferFilter = "all" | "active" | "queued" | "done" | "failed";
export type SettingsTab = "general" | "appearance";

/** Pages drawn inside the shell, with the top bar and the deck. */
export type ShellRoute =
  | { page: "search"; query: string | null }
  | { page: "transfers"; uploads: boolean; filter: TransferFilter }
  | { page: "rooms"; room: string | null }
  | { page: "chat"; user: string | null }
  | { page: "browse"; user: string | null; folder: string | null }
  | { page: "users"; user: string | null }
  | { page: "settings"; tab: SettingsTab };

/** The page an MCP app's authorization request waits on, drawn without the
 * shell. */
export type ConsentRoute = { page: "consent"; request: string };

/** Every route; a page drawn without the shell joins this union and gets
 * its own case in `App`. */
export type Route = ShellRoute | ConsentRoute;

export type Page = ShellRoute["page"];
export type RouteOf<P extends Page> = Extract<ShellRoute, { page: P }>;

const SHELL_PAGES: Page[] = ["search", "transfers", "rooms", "chat", "browse", "users", "settings"];

export function isShellRoute(route: Route): route is ShellRoute {
  return (SHELL_PAGES as string[]).includes(route.page);
}

const TRANSFER_FILTERS: TransferFilter[] = ["all", "active", "queued", "done", "failed"];
const SETTINGS_TABS: SettingsTab[] = ["general", "appearance"];

/** Paths seekd answers itself, or will; the web UI never claims them. */
const RESERVED = ["/oauth", "/api", "/mcp", "/healthz", "/readyz"];

export function isReserved(pathname: string): boolean {
  return RESERVED.some((prefix) => pathname === prefix || pathname.startsWith(`${prefix}/`));
}

export function pageRoute(page: Page): ShellRoute {
  switch (page) {
    case "search":
      return { page, query: null };
    case "transfers":
      return { page, uploads: false, filter: "all" };
    case "rooms":
      return { page, room: null };
    case "chat":
    case "users":
      return { page, user: null };
    case "browse":
      return { page, user: null, folder: null };
    case "settings":
      return { page, tab: "general" };
  }
}

function decode(segment: string): string | null {
  try {
    return decodeURIComponent(segment);
  } catch {
    return null;
  }
}

// Browsers collapse "." and ".." path segments, encoded or not, so such
// names travel in the query instead.
function fitsPath(name: string): boolean {
  return !/^\.+$/.test(name);
}

/** The name in `/<page>/<name>`, or in `?<key>=` when it can't be a path
 * segment; `undefined` when the path doesn't fit. */
function nameOf(rest: string[], params: URLSearchParams, key: string): string | null | undefined {
  const [segment, ...extra] = rest;
  if (extra.length > 0) return undefined;
  if (segment === undefined) return params.get(key) || null;
  return decode(segment) ?? undefined;
}

/** The route for a location, or `null` for a path the web UI doesn't know. */
export function parseRoute(pathname: string, search: string): Route | null {
  const params = new URLSearchParams(search);
  const [first, ...rest] = pathname.split("/").filter(Boolean);
  switch (first) {
    case undefined:
      return null;
    case "search":
      return rest.length === 0 ? { page: "search", query: params.get("q") || null } : null;
    case "transfers": {
      const sub = rest.join("/");
      if (sub !== "" && sub !== "downloads" && sub !== "uploads") return null;
      const filter = TRANSFER_FILTERS.find((f) => f === params.get("filter")) ?? "all";
      return { page: "transfers", uploads: sub === "uploads", filter };
    }
    case "rooms": {
      const room = nameOf(rest, params, "room");
      return room === undefined ? null : { page: "rooms", room };
    }
    case "chat":
    case "users": {
      const user = nameOf(rest, params, "user");
      return user === undefined ? null : { page: first, user };
    }
    case "browse": {
      const user = nameOf(rest, params, "user");
      if (user === undefined) return null;
      return { page: "browse", user, folder: user === null ? null : params.get("folder") || null };
    }
    case "settings": {
      if (rest.length === 0) return { page: "settings", tab: "general" };
      const tab = SETTINGS_TABS.find((t) => t === rest[0]);
      return tab && rest.length === 1 ? { page: "settings", tab } : null;
    }
    case "oauth": {
      const request = params.get("request");
      return rest.length === 1 && rest[0] === "consent" && request ? { page: "consent", request } : null;
    }
    default:
      return null;
  }
}

function withQuery(path: string, entries: [string, string | null][]): string {
  const params = new URLSearchParams();
  for (const [key, value] of entries) if (value) params.set(key, value);
  const query = params.toString();
  return query ? `${path}?${query}` : path;
}

function withName(page: string, key: string, name: string | null, extra: [string, string | null][] = []): string {
  if (!name) return withQuery(`/${page}`, extra);
  if (!fitsPath(name)) return withQuery(`/${page}`, [[key, name], ...extra]);
  return withQuery(`/${page}/${encodeURIComponent(name)}`, extra);
}

export function formatRoute(route: Route): string {
  switch (route.page) {
    case "search":
      return withQuery("/search", [["q", route.query]]);
    case "transfers":
      return withQuery(route.uploads ? "/transfers/uploads" : "/transfers", [
        ["filter", route.filter === "all" ? null : route.filter],
      ]);
    case "rooms":
      return withName("rooms", "room", route.room);
    case "chat":
    case "users":
      return withName(route.page, "user", route.user);
    case "browse":
      return withName("browse", "user", route.user, [["folder", route.user ? route.folder : null]]);
    case "settings":
      return route.tab === "general" ? "/settings" : `/settings/${route.tab}`;
    case "consent":
      return withQuery("/oauth/consent", [["request", route.request]]);
  }
}

const listeners = new Set<() => void>();
const lastByPage = new Map<Page, ShellRoute>();
let cachedLocation: string | null = null;
let cachedRoute: Route | null = null;

function currentRoute(): Route | null {
  const here = location.pathname + location.search;
  if (here !== cachedLocation) {
    cachedLocation = here;
    cachedRoute = parseRoute(location.pathname, location.search);
    if (cachedRoute && isShellRoute(cachedRoute)) lastByPage.set(cachedRoute.page, cachedRoute);
  }
  return cachedRoute;
}

function emit() {
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/** Sends a path the web UI doesn't know to `/search`; reserved paths stay. */
function normalize() {
  if (parseRoute(location.pathname, location.search) === null && !isReserved(location.pathname)) {
    history.replaceState(null, "", "/search");
  }
}

export function startRouter() {
  normalize();
  window.addEventListener("popstate", () => {
    normalize();
    emit();
  });
}

export function navigate(route: Route, options: { replace?: boolean } = {}) {
  const target = formatRoute(route);
  if (target !== location.pathname + location.search) {
    if (options.replace) history.replaceState(null, "", target);
    else history.pushState(null, "", target);
  }
  emit();
}

/** The current route; `null` on a reserved path no screen handles. */
export function useRoute(): Route | null {
  return useSyncExternalStore(subscribe, currentRoute);
}

/** Where a page was last left, so its top-bar tab returns there. */
export function lastRoute(page: Page): ShellRoute {
  return lastByPage.get(page) ?? pageRoute(page);
}
