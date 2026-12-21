import type { ChatLine, Gap } from "./api/types";
import type { GapReason } from "./api/generated/GapReason";

export type ChatItem =
  | { kind: "line"; line: ChatLine }
  /** `reason` is null when merged gaps had different reasons. */
  | { kind: "gap"; from: number; to: number; reason: GapReason | null };

/** The lines of a conversation with a divider where Seek was offline. A gap
 * shows only after a line older than it, so a conversation that started
 * later isn't marked, and gaps with no line between them become one. */
export function withGaps(lines: ChatLine[], gaps: Gap[]): ChatItem[] {
  const items: ChatItem[] = [];
  let pending: Extract<ChatItem, { kind: "gap" }> | null = null;
  let next = 0;
  const take = (before: number) => {
    for (; next < gaps.length && gaps[next]!.from < before; next++) {
      const gap = gaps[next]!;
      if (items.length === 0) continue;
      pending = pending
        ? {
            kind: "gap",
            from: pending.from,
            to: Math.max(pending.to, gap.to),
            reason: pending.reason === gap.reason ? gap.reason : null,
          }
        : { kind: "gap", from: gap.from, to: gap.to, reason: gap.reason };
    }
  };
  for (const line of lines) {
    take(line.time);
    if (pending) items.push(pending);
    pending = null;
    items.push({ kind: "line", line });
  }
  take(Infinity);
  if (pending) items.push(pending);
  return items;
}

export function gapText(gap: { from: number; to: number; reason: GapReason | null }, format: (millis: number) => string) {
  const what = gap.reason === "ServerDisconnected" ? "Seek wasn't connected to the Soulseek server" : "Seek was offline";
  return `${what} from ${format(gap.from)} to ${format(gap.to)}; messages may be missing.`;
}
