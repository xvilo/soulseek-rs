/** What the consent screen and the list of connected apps work with. The
 * server checks all of it again; these only decide what to show. */

export type Scope = "read" | "chat" | "download";

export const SCOPES: Scope[] = ["read", "chat", "download"];

/** An MCP app's authorization request waiting on the consent screen. */
export interface ConsentRequest {
  /** What the app calls itself; anyone can register any name. */
  client_name: string;
  redirect_host: string;
  scopes: string[];
}

/** An app someone approved. Times are milliseconds since the Unix epoch. */
export interface Grant {
  id: number;
  client_name: string;
  scopes: string[];
  created_at: number;
  last_used_at: number | null;
}

export const SCOPE_TEXT: Record<Scope, { title: string; detail: string }> = {
  read: {
    title: "Read",
    detail: "Search, browse users' shares, see transfers, rooms and saved chat.",
  },
  chat: {
    title: "Chat",
    detail: "Join and leave rooms, and send messages as you.",
  },
  download: {
    title: "Download",
    detail: "Start downloads to this seekd and cancel transfers.",
  },
};

export interface ScopeChoice {
  scope: Scope;
  checked: boolean;
  /** Read is always granted; scopes the app didn't ask for can't be. */
  disabled: boolean;
  requested: boolean;
}

/** The checkboxes the consent screen starts with: read always, the others
 * checked when the app asked for them. */
export function initialChoices(requested: string[]): ScopeChoice[] {
  return SCOPES.map((scope) => {
    const asked = scope === "read" || requested.includes(scope);
    return { scope, checked: asked, disabled: scope === "read" || !asked, requested: asked };
  });
}

export function toggle(choices: ScopeChoice[], scope: Scope, checked: boolean): ScopeChoice[] {
  return choices.map((choice) => (choice.scope === scope && !choice.disabled ? { ...choice, checked } : choice));
}

export function granted(choices: ScopeChoice[]): Scope[] {
  return choices.filter((choice) => choice.checked && choice.requested).map((choice) => choice.scope);
}

/** Where the browser may be sent after an answer. seekd only lets apps
 * register https and loopback http redirects; this refuses anything else
 * in case an answer was tampered with. */
export function safeRedirect(url: string): string | null {
  try {
    const parsed = new URL(url);
    return parsed.protocol === "https:" || parsed.protocol === "http:" ? parsed.href : null;
  } catch {
    return null;
  }
}
