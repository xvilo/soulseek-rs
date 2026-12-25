// A copy of `ChatLine::plain_text` in `crates/slsk-model/src/api.rs`;
// seekd works out `content`, so nothing is unpacked here.
import type { ChatLine } from "./api/types";

export const UNSUPPORTED_MESSAGE = "Seek can't show this message";

/** Whether the line says anything to a person. */
export function isShown(line: ChatLine): boolean {
  return line.content?.type !== "Hidden";
}

/** The line as plain text to go with the sender's name. */
export function plainText(line: ChatLine): string {
  const content = line.content;
  switch (content?.type) {
    case undefined:
    case "Hidden":
      return line.text;
    case "Action":
      return `*${content.data}*`;
    case "Text":
      return content.data;
    case "Reply":
      return `Reply to ${content.data.to}: ${content.data.text}`;
    case "Reaction":
      return `Reacted ${content.data.emoji} to a message from ${content.data.to}`;
    case "Activity":
      return `*${content.data}*`;
    case "Unsupported":
      return UNSUPPORTED_MESSAGE;
  }
}
