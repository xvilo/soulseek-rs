import {
  applyEvent,
  closeBrowse,
  closePrivateChat,
  closeSearch,
  emptyState,
  forgetUserInfoFailure,
  markPrivateChatRead,
  markRoomRead,
  startBrowse,
  startSearch,
} from "./reducer";
import { LOST_AGAIN, NO_OUTCOME, PendingBrowses } from "./browses";
import { alertFor } from "../notifications";
import type { ConsentRequest, Grant, Scope } from "../oauth";
import type { Appearance } from "../theme";
import type {
  Alert,
  AppState,
  Capabilities,
  ChatLine,
  ChatTarget,
  ClientMessage,
  Command,
  NoticeLevel,
  ServerMessage,
} from "./types";

export const SEARCH_IDS_PER_RANGE = 2 ** 20;
const RECONNECT_DELAYS_MS = [1000, 2000, 5000, 10000];
const BROWSE_CHECK_MS = 5000;
const TOKEN_KEY = "seek.token";

export type LinkStatus = "connecting" | "open" | "retrying" | "rejected";

export interface Notification {
  id: number;
  level: NoticeLevel;
  text: string;
}

export interface Pairing {
  link: string;
  svg: string;
}

export interface Snapshot {
  state: AppState;
  link: LinkStatus;
  capabilities: Capabilities;
}

export interface HistoryPage {
  lines: ChatLine[];
  more: boolean;
}

type Listener = () => void;
type NoticeListener = (notification: Notification) => void;
type AlertListener = (alert: Alert) => void;

/** A browser's push subscription, as `PushSubscription.toJSON()` gives it. */
export interface PushSubscriptionJson {
  endpoint: string;
  keys: { p256dh: string; auth: string };
}

export function savedToken(): string | null {
  return localStorage.getItem(TOKEN_KEY);
}

export function saveToken(token: string | null) {
  if (token) localStorage.setItem(TOKEN_KEY, token);
  else localStorage.removeItem(TOKEN_KEY);
}

function socketUrl(): string {
  const scheme = location.protocol === "https:" ? "wss" : "ws";
  return `${scheme}://${location.host}/api/ws`;
}

export class SeekSocket {
  private socket: WebSocket | null = null;
  private snapshot: Snapshot = { state: emptyState(), link: "connecting", capabilities: { store: false, mcp: false } };
  private historyWaiters = new Map<string, ((page: HistoryPage | null) => void)[]>();
  private listeners = new Set<Listener>();
  private noticeListeners = new Set<NoticeListener>();
  private alertListeners = new Set<AlertListener>();
  private nextSearchId = 1;
  private searchRange: number | null = null;
  private stoppedAt = new Map<number, number>();
  private everHello = false;
  private helloOnThisSocket = false;
  private browses = new PendingBrowses();
  private browseCheck: ReturnType<typeof setInterval> | undefined;
  private attempt = 0;
  private retryTimer: ReturnType<typeof setTimeout> | undefined;
  private closed = false;
  private noticeCounter = 0;

  constructor(private readonly token: string) {}

  start() {
    this.closed = false;
    clearInterval(this.browseCheck);
    this.browseCheck = setInterval(() => this.failOverdueBrowses(), BROWSE_CHECK_MS);
    this.open();
  }

  getSnapshot = (): Snapshot => this.snapshot;

  subscribe = (listener: Listener): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  onNotice(listener: NoticeListener): () => void {
    this.noticeListeners.add(listener);
    return () => this.noticeListeners.delete(listener);
  }

  /** Events that call for a notification, as `alertFor` decides. */
  onAlert(listener: AlertListener): () => void {
    this.alertListeners.add(listener);
    return () => this.alertListeners.delete(listener);
  }

  close() {
    this.closed = true;
    clearTimeout(this.retryTimer);
    clearInterval(this.browseCheck);
    this.socket?.close();
    this.socket = null;
  }

  send(command: Command): boolean {
    return this.sendMessage({ type: "Command", data: command });
  }

  private sendMessage(message: ClientMessage): boolean {
    if (this.socket?.readyState !== WebSocket.OPEN || this.snapshot.link !== "open") {
      this.notify("Warning", "Not connected to seekd, so that didn't go through.");
      return false;
    }
    this.socket.send(JSON.stringify(message));
    return true;
  }

  /** Logs in. A seekd with a database saves the login for its next start
   * when `remember` is set, and forgets any saved one when it isn't. */
  login(username: string, password: string, remember: boolean): boolean {
    if (!this.snapshot.capabilities.store) return this.send({ type: "Connect", data: { username, password } });
    return this.sendMessage({ type: "Login", data: { username, password, remember } });
  }

  /** Lines of a conversation at or before `before` (ms), leaving out the
   * `skip` newest of those, which the caller already has. `null` when
   * seekd couldn't be asked or didn't answer. */
  loadHistory(target: ChatTarget, before: number | null, skip: number, limit: number): Promise<HistoryPage | null> {
    if (!this.sendMessage({ type: "LoadHistory", data: { target, before, skip, limit } })) {
      return Promise.resolve(null);
    }
    const key = JSON.stringify(target);
    return new Promise((resolve) => {
      this.historyWaiters.set(key, [...(this.historyWaiters.get(key) ?? []), resolve]);
    });
  }

  private answerHistory(target: ChatTarget, page: HistoryPage | null) {
    const key = JSON.stringify(target);
    const waiters = this.historyWaiters.get(key) ?? [];
    this.historyWaiters.delete(key);
    for (const resolve of waiters) resolve(page);
  }

  search(query: string): number | null {
    const id = this.nextSearchId;
    if (!this.send({ type: "Search", data: { id, query } })) return null;
    this.nextSearchId++;
    this.update((state) => startSearch(state, id, query));
    return id;
  }

  closeSearch(id: number) {
    this.update((state) => closeSearch(state, id));
    this.send({ type: "CancelSearch", data: id });
  }

  browse(username: string): boolean {
    if (!this.send({ type: "BrowseUser", data: username })) return false;
    this.browses.started(username, Date.now());
    this.update((state) => startBrowse(state, username));
    return true;
  }

  /** Asks the server for someone's status and stats, and them for the rest. */
  askAbout(username: string): boolean {
    if (!this.send({ type: "WatchUser", data: username })) return false;
    this.update((state) => forgetUserInfoFailure(state, username));
    return this.send({ type: "GetUserInfo", data: username });
  }

  closeBrowse(username: string) {
    this.browses.finished(username);
    this.update((state) => closeBrowse(state, username));
  }

  private failBrowse(username: string, reason: string) {
    this.update((state) => applyEvent(state, { type: "BrowseFailed", data: { username, reason } }));
  }

  private failOverdueBrowses() {
    for (const username of this.browses.overdue(Date.now())) this.failBrowse(username, NO_OUTCOME);
  }

  private askAgainForBrowses() {
    const loading = Object.entries(this.snapshot.state.browses)
      .filter(([, browse]) => browse?.type === "Loading")
      .map(([username]) => username);
    const { askAgain, giveUp } = this.browses.reconnected(loading, Date.now());
    for (const username of giveUp) this.failBrowse(username, LOST_AGAIN);
    for (const username of askAgain) this.send({ type: "BrowseUser", data: username });
  }

  closePrivateChat(username: string) {
    this.update((state) => closePrivateChat(state, username));
  }

  markRoomRead(room: string) {
    this.update((state) => markRoomRead(state, room));
  }

  markPrivateChatRead(username: string) {
    this.update((state) => markPrivateChatRead(state, username));
  }

  notify(level: NoticeLevel, text: string) {
    const notification = { id: ++this.noticeCounter, level, text };
    for (const listener of this.noticeListeners) listener(notification);
  }

  private open() {
    this.setLink(this.everHello ? "retrying" : "connecting");
    let socket: WebSocket;
    try {
      socket = new WebSocket(socketUrl(), ["seek.v1", `seek.token.${this.token}`]);
    } catch {
      // A token with characters a subprotocol can't hold, such as "/" or "=".
      this.setLink("rejected");
      return;
    }
    this.socket = socket;
    this.helloOnThisSocket = false;
    socket.onmessage = (message) => this.receive(message.data);
    socket.onclose = () => {
      if (this.socket !== socket || this.closed) return;
      this.socket = null;
      const waiting = [...this.historyWaiters.values()].flat();
      this.historyWaiters.clear();
      for (const resolve of waiting) resolve(null);
      if (!this.everHello) {
        void this.checkToken().then((accepted) => {
          if (this.closed) return;
          if (accepted === false) this.setLink("rejected");
          else this.retry();
        });
        return;
      }
      if (this.snapshot.link === "open") {
        this.notify("Warning", "Lost the connection to seekd. Trying again…");
      }
      this.retry();
    };
  }

  private retry() {
    this.setLink("retrying");
    const delay = RECONNECT_DELAYS_MS[Math.min(this.attempt, RECONNECT_DELAYS_MS.length - 1)];
    this.attempt += 1;
    this.retryTimer = setTimeout(() => this.open(), delay);
  }

  /** The theme to draw with; `null` when seekd can't be asked. */
  async appearance(): Promise<Appearance | null> {
    try {
      const response = await fetch("/api/appearance", { headers: { Authorization: `Bearer ${this.token}` } });
      return response.ok ? ((await response.json()) as Appearance) : null;
    } catch {
      return null;
    }
  }

  /** A link and QR code (SVG) that pair an app with this seekd at the
   * address this page reached it on, unless seekd has a public URL set. */
  async pairing(): Promise<Pairing | null> {
    const query = new URLSearchParams({ url: socketUrl(), name: location.hostname });
    try {
      const response = await fetch(`/api/pair?${query}`, { headers: { Authorization: `Bearer ${this.token}` } });
      return response.ok ? ((await response.json()) as Pairing) : null;
    } catch {
      return null;
    }
  }

  /** A pending MCP authorization request, or why it can't be shown. */
  async consentRequest(id: string): Promise<ConsentRequest | { error: string }> {
    try {
      const response = await fetch(`/api/oauth/requests/${encodeURIComponent(id)}`, {
        headers: { Authorization: `Bearer ${this.token}` },
      });
      if (response.ok) return (await response.json()) as ConsentRequest;
      return { error: (await response.text()) || `seekd answered ${response.status}.` };
    } catch {
      return { error: "Couldn't reach seekd." };
    }
  }

  /** Approves with `scopes`, or denies when `scopes` is `null`. Returns the
   * address to send the browser back to the app with. */
  async answerConsent(id: string, scopes: Scope[] | null): Promise<{ redirect: string } | { error: string }> {
    const action = scopes ? "approve" : "deny";
    try {
      const response = await fetch(`/api/oauth/requests/${encodeURIComponent(id)}/${action}`, {
        method: "POST",
        headers: { Authorization: `Bearer ${this.token}`, "Content-Type": "application/json" },
        body: scopes ? JSON.stringify({ scopes }) : undefined,
      });
      if (response.ok) return (await response.json()) as { redirect: string };
      return { error: (await response.text()) || `seekd answered ${response.status}.` };
    } catch {
      return { error: "Couldn't reach seekd." };
    }
  }

  /** The key to subscribe to seekd's web push with; `null` when seekd sends
   * none or can't be asked. */
  async pushKey(): Promise<string | null> {
    try {
      const response = await fetch("/api/push/key", { headers: { Authorization: `Bearer ${this.token}` } });
      return response.ok ? ((await response.json()) as { key: string }).key : null;
    } catch {
      return null;
    }
  }

  async pushSubscribe(subscription: PushSubscriptionJson): Promise<boolean> {
    return this.postJson("/api/push/subscribe", subscription);
  }

  async pushUnsubscribe(endpoint: string): Promise<boolean> {
    return this.postJson("/api/push/unsubscribe", { endpoint });
  }

  private async postJson(path: string, body: unknown): Promise<boolean> {
    try {
      const response = await fetch(path, {
        method: "POST",
        headers: { Authorization: `Bearer ${this.token}`, "Content-Type": "application/json" },
        body: JSON.stringify(body),
      });
      return response.ok;
    } catch {
      return false;
    }
  }

  /** The MCP apps someone approved, or `null` when seekd didn't say. */
  async grants(): Promise<Grant[] | null> {
    try {
      const response = await fetch("/api/oauth/grants", { headers: { Authorization: `Bearer ${this.token}` } });
      return response.ok ? ((await response.json()) as Grant[]) : null;
    } catch {
      return null;
    }
  }

  async revokeGrant(id: number): Promise<boolean> {
    try {
      const response = await fetch(`/api/oauth/grants/${id}`, {
        method: "DELETE",
        headers: { Authorization: `Bearer ${this.token}` },
      });
      return response.ok || response.status === 404;
    } catch {
      return false;
    }
  }

  // A browser can't see why a WebSocket closed, so a failed first attempt
  // asks seekd whether the token is right. `null` means seekd didn't say.
  private async checkToken(): Promise<boolean | null> {
    try {
      const response = await fetch("/api/auth", { headers: { Authorization: `Bearer ${this.token}` } });
      if (response.status === 401) return false;
      return response.ok ? true : null;
    } catch {
      return null;
    }
  }

  private receive(data: unknown) {
    if (typeof data !== "string") return;
    let message: ServerMessage;
    try {
      message = JSON.parse(data) as ServerMessage;
    } catch {
      return;
    }
    if (message.type === "History") {
      const { target, lines, more } = message.data;
      this.answerHistory(target, { lines, more });
      return;
    }
    if (message.type === "Hello") {
      const { search_range, state, capabilities } = message.data;
      if (this.everHello && this.attempt > 0) this.notify("Info", "Connected to seekd again.");
      // A later hello on the same socket follows lagging, and seekd asks
      // again for this front-end's browses itself.
      const reconnected = this.everHello && !this.helloOnThisSocket;
      this.helloOnThisSocket = true;
      this.everHello = true;
      this.attempt = 0;
      this.useSearchRange(search_range);
      this.snapshot = {
        link: "open",
        capabilities,
        state: applyEvent(applyEvent(this.snapshot.state, { type: "StateReplaced", data: state }), {
          type: "Connection",
          data: state.connection,
        }),
      };
      this.emit();
      if (reconnected) this.askAgainForBrowses();
      return;
    }
    const event = message.data;
    if (event.type === "BrowseResult" || event.type === "BrowseFailed") this.browses.finished(event.data.username);
    const alert = alertFor(this.snapshot.state, event);
    this.update((state) => applyEvent(state, event));
    if (alert) for (const listener of this.alertListeners) listener(alert);
    if (event.type === "Notice") this.notify(event.data.level, event.data.text);
  }

  // Search tabs outlive a reconnect, so a range given again continues where
  // it stopped instead of repeating the ids of tabs still open.
  private useSearchRange(range: number) {
    if (this.searchRange !== null) this.stoppedAt.set(this.searchRange, this.nextSearchId);
    this.nextSearchId = this.stoppedAt.get(range) ?? range * SEARCH_IDS_PER_RANGE + 1;
    this.searchRange = range;
  }

  private update(change: (state: AppState) => AppState) {
    const state = change(this.snapshot.state);
    if (state === this.snapshot.state) return;
    this.snapshot = { ...this.snapshot, state };
    this.emit();
  }

  private setLink(link: LinkStatus) {
    if (this.snapshot.link === link) return;
    this.snapshot = { ...this.snapshot, link };
    this.emit();
  }

  private emit() {
    for (const listener of this.listeners) listener();
  }
}
