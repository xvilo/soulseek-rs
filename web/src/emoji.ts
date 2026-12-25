import data from "./emoji.json";

// A copy of `slsk_model::emoji`, checked against what it finds in
// emoji.test.ts. The list is made from it too.

export interface Emoji {
  text: string;
  /** Such as "grinning face". */
  name: string;
  /** What to type between colons, the usual one first. */
  codes: string[];
}

export interface Group {
  title: string;
  emoji: Emoji[];
}

export interface Found {
  emoji: Emoji;
  /** The code that matched, or the usual one when only the name did. */
  code: string;
}

export interface Range {
  start: number;
  end: number;
}

export const GROUPS: Group[] = data.map((group) => ({
  title: group.title,
  emoji: group.emoji.map(([text, name, codes]) => ({ text: text!, name: name!, codes: codes!.split(" ") })),
}));

const ALL = GROUPS.flatMap((group) => group.emoji);
const BY_CODE = new Map(ALL.flatMap((emoji) => emoji.codes.map((code) => [code, emoji] as const)));
const BY_TEXT = new Map(ALL.map((emoji) => [emoji.text, emoji] as const));

function codeFromName(name: string): string {
  return name
    .toLowerCase()
    .split(/[^\p{Alphabetic}\p{N}]+/u)
    .filter(Boolean)
    .join("_");
}

function startsAWord(text: string, query: string): boolean {
  return text.startsWith(query) || text.includes(`_${query}`);
}

type Match = [rank: number, length: number, found: Found];

const compare = (a: Match, b: Match) => a[0] - b[0] || a[1] - b[1];

function bestMatch(emoji: Emoji, query: string): Match | null {
  // Two letters are inside so many words that ":DD" would find something.
  const anywhere = query.length > 2;
  const matches: Match[] = [];
  for (const code of emoji.codes) {
    const rank =
      code === query
        ? 0
        : code.startsWith(query)
          ? 1
          : startsAWord(code, query)
            ? 2
            : anywhere && code.includes(query)
              ? 4
              : null;
    if (rank !== null) matches.push([rank, code.length, { emoji, code }]);
  }
  const name = codeFromName(emoji.name);
  const rank = startsAWord(name, query) ? 3 : anywhere && name.includes(query) ? 5 : null;
  if (rank !== null) matches.push([rank, name.length, { emoji, code: emoji.codes[0]! }]);
  return matches.sort(compare)[0] ?? null;
}

/** The emoji whose code or name has `query` in it, best match first. */
export function search(query: string, limit = Infinity): Found[] {
  const wanted = query.trim().toLowerCase().replaceAll(" ", "_");
  if (!wanted) return [];
  return ALL.map((emoji) => bestMatch(emoji, wanted))
    .filter((match) => match !== null)
    .sort(compare)
    .slice(0, limit)
    .map(([, , found]) => found);
}

/** A ":" counts only where a word could start, so 10:30 and
 * https://host:80 are left alone. */
function mayOpen(before: string): boolean {
  return !/[\p{Alphabetic}\p{N}:/]$/u.test(before);
}

/** Where the code being typed at `cursor` is, with its ":", when it's long
 * enough to look up. */
export function typedCode(text: string, cursor: number): Range | null {
  const start = text.slice(0, cursor).search(/:[A-Za-z0-9_+-]{2,}$/);
  return start >= 0 && mayOpen(text.slice(0, start)) ? { start, end: cursor } : null;
}

/** The whole ":code:" that ends at `cursor`, and the emoji it names. */
export function closedCode(text: string, cursor: number): (Range & { emoji: Emoji }) | null {
  const match = /:([A-Za-z0-9_+-]+):$/.exec(text.slice(0, cursor));
  if (!match || !mayOpen(text.slice(0, match.index))) return null;
  const emoji = BY_CODE.get(match[1]!.toLowerCase());
  return emoji ? { start: match.index, end: cursor, emoji } : null;
}

/** `text` with every whole ":code:" as the emoji it names. */
export function replaceCodes(text: string): string {
  let replaced = "";
  let rest = text;
  for (let open = rest.indexOf(":"); open >= 0; open = rest.indexOf(":")) {
    replaced += rest.slice(0, open);
    const code = /^:([A-Za-z0-9_+-]+):/.exec(rest.slice(open))?.[1];
    const emoji = code && mayOpen(replaced) ? BY_CODE.get(code.toLowerCase()) : undefined;
    replaced += emoji ? emoji.text : ":";
    rest = rest.slice(open + (emoji ? code!.length + 2 : 1));
  }
  return replaced + rest;
}

const RECENT_KEY = "seek.recent-emoji";
const RECENT_MAX = 18;

/** Newest first. */
export function recentEmoji(): Emoji[] {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(RECENT_KEY) ?? "[]");
    if (!Array.isArray(saved)) return [];
    return saved.map((text) => BY_TEXT.get(text as string)).filter((emoji) => emoji !== undefined);
  } catch {
    return [];
  }
}

export function rememberEmoji(emoji: Emoji): void {
  const texts = [emoji, ...recentEmoji().filter((other) => other !== emoji)].map((other) => other.text);
  try {
    localStorage.setItem(RECENT_KEY, JSON.stringify(texts.slice(0, RECENT_MAX)));
  } catch {
    // Without storage there's just no list.
  }
}
