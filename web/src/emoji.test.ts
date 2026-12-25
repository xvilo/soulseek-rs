import { describe, expect, it } from "vitest";
import searches from "./api/fixtures/emoji-search.json";
import { closedCode, GROUPS, replaceCodes, search, typedCode } from "./emoji";

describe("search", () => {
  it.each(searches)("finds what the apps find for $query", ({ query, found }) => {
    expect(search(query, 12).map(({ emoji, code }) => [emoji.text, code])).toEqual(found);
  });

  it("has nine groups", () => {
    expect(GROUPS).toHaveLength(9);
  });
});

describe("typedCode", () => {
  const typed = (text: string) => {
    const range = typedCode(text, text.length);
    return range && text.slice(range.start, range.end);
  };

  it("starts at a colon that starts a word", () => {
    expect(typed(":sm")).toBe(":sm");
    expect(typed("hé 🎧 (:+1")).toBe(":+1");
    expect(typed("🐱:do"), "right after an emoji").toBe(":do");
    expect(typedCode("say :smile now", 8)).toEqual({ start: 4, end: 8 });
  });

  it.each([":D", ":s", "10:30", "https://host:80", "::sm", ":sm ", ":-)", "smile", ""])("leaves %j alone", (text) => {
    expect(typed(text)).toBeNull();
  });
});

describe("closedCode", () => {
  it("needs a known name between two colons", () => {
    expect(closedCode("hé :smile:", 10)).toMatchObject({ start: 3, end: 10, emoji: { text: "😄" } });
    for (const text of [":smile", ":nothing_like_it:", "10:100:", "::", ":", ""]) {
      expect(closedCode(text, text.length), text).toBeNull();
    }
  });
});

describe("replaceCodes", () => {
  it("turns whole codes into emoji", () => {
    expect(replaceCodes("nice :Smile: :+1:")).toBe("nice 😄 👍");
    expect(replaceCodes(":cat::dog:")).toBe("🐱🐶");
  });

  it.each(["at 10:100:20", ":nothing_like_it:", "a: b :", ":smile", "::", ""])("leaves %j alone", (text) => {
    expect(replaceCodes(text)).toBe(text);
  });
});
