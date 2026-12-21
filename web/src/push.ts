// Desktop notifications in the browser: shown by the page while a tab is
// open, and by the service worker from seekd's web push when none is.
// Both need a secure context: https, or http://localhost.
import type { PushSubscriptionJson, SeekSocket } from "./api/socket";
import type { Alert } from "./api/types";
import { routeShows, targetUrl } from "./notifications";
import { navigate, parseRoute } from "./router";

const CHOICE_KEY = "seek.notifications";

export type BrowserNotifications =
  /** The browser has no Notification API or service workers. */
  | "unsupported"
  /** Served over plain http from another machine. */
  | "insecure"
  | "blocked"
  | "off"
  /** On while a tab is open; this browser or seekd has no web push. */
  | "tab-only"
  | "on";

function supported(): boolean {
  return typeof window !== "undefined" && "Notification" in window && "serviceWorker" in navigator;
}

function pushSupported(): boolean {
  return supported() && "PushManager" in window;
}

function chosen(): boolean {
  return localStorage.getItem(CHOICE_KEY) === "on";
}

export function browserNotifications(push: boolean): BrowserNotifications {
  if (!supported()) return "unsupported";
  if (!window.isSecureContext) return "insecure";
  if (Notification.permission === "denied") return "blocked";
  if (Notification.permission !== "granted" || !chosen()) return "off";
  return push ? "on" : "tab-only";
}

/** Registers the service worker, which needs no permission, and follows the
 * pages it asks to open when a notification is clicked. */
export function startServiceWorker() {
  if (!supported() || !window.isSecureContext) return;
  void navigator.serviceWorker.register("/sw.js").catch(() => {});
  navigator.serviceWorker.addEventListener("message", (event: MessageEvent) => {
    const data = event.data as { type?: string; url?: string } | null;
    if (data?.type !== "seek.open" || typeof data.url !== "string") return;
    const url = new URL(data.url, location.origin);
    const route = parseRoute(url.pathname, url.search);
    if (route) navigate(route);
  });
}

function keyBytes(key: string): Uint8Array<ArrayBuffer> {
  const base64 = (key + "=".repeat((4 - (key.length % 4)) % 4)).replace(/-/g, "+").replace(/_/g, "/");
  const raw = atob(base64);
  const bytes = new Uint8Array(new ArrayBuffer(raw.length));
  for (let i = 0; i < raw.length; i++) bytes[i] = raw.charCodeAt(i);
  return bytes;
}

function sameKey(subscription: PushSubscription, key: Uint8Array): boolean {
  const current = subscription.options.applicationServerKey;
  if (!current) return false;
  const bytes = new Uint8Array(current);
  return bytes.length === key.length && bytes.every((byte, i) => byte === key[i]);
}

/** Makes sure seekd knows this browser's push subscription, subscribing
 * again when seekd's key changed. True when web push is on. */
export async function syncPush(socket: SeekSocket): Promise<boolean> {
  if (!pushSupported() || !window.isSecureContext || Notification.permission !== "granted" || !chosen()) {
    return false;
  }
  const key = await socket.pushKey();
  if (!key) return false;
  try {
    const registration = await navigator.serviceWorker.ready;
    const bytes = keyBytes(key);
    let subscription = await registration.pushManager.getSubscription();
    if (subscription && !sameKey(subscription, bytes)) {
      await subscription.unsubscribe();
      subscription = null;
    }
    subscription ??= await registration.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: bytes });
    return await socket.pushSubscribe(subscription.toJSON() as PushSubscriptionJson);
  } catch {
    return false;
  }
}

/** Asks for permission; only call it from a click. Returns what to tell
 * the user when it didn't work out. */
export async function turnOn(socket: SeekSocket): Promise<{ push: boolean; problem: string | null }> {
  if (!supported()) return { push: false, problem: "This browser can't show notifications." };
  if (!window.isSecureContext) {
    return { push: false, problem: "Browsers only allow notifications on https:// or http://localhost." };
  }
  const permission = await Notification.requestPermission();
  if (permission !== "granted") {
    return { push: false, problem: "The browser didn't allow notifications. Change it in the site's settings." };
  }
  localStorage.setItem(CHOICE_KEY, "on");
  const push = await syncPush(socket);
  return {
    push,
    problem: push ? null : "Notifications show while a Seek tab is open, but this browser or seekd has no web push.",
  };
}

export async function turnOff(socket: SeekSocket) {
  localStorage.setItem(CHOICE_KEY, "off");
  if (!pushSupported()) return;
  try {
    const registration = await navigator.serviceWorker.ready;
    const subscription = await registration.pushManager.getSubscription();
    if (!subscription) return;
    await socket.pushUnsubscribe(subscription.endpoint);
    await subscription.unsubscribe();
  } catch {
    // Nothing left to undo that the user could act on.
  }
}

/** Shows `alert` unless the visible page already shows what it is about. */
export async function showAlert(alert: Alert) {
  if (!supported() || Notification.permission !== "granted" || !chosen()) return;
  const here = parseRoute(location.pathname, location.search);
  if (document.visibilityState === "visible" && routeShows(here, alert.target)) return;
  const url = targetUrl(alert.target);
  try {
    const registration = await navigator.serviceWorker.ready;
    await registration.showNotification(alert.title, { body: alert.body, tag: url, data: { url } });
  } catch {
    // A notification that can't be shown leaves the in-page view as it is.
  }
}
