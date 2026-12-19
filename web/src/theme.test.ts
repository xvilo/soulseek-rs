import { expect, test } from "vitest";
import { type Appearance, contrast, nameColor } from "./theme";

const DECK: Appearance["colors"] = {
  background: "#1c1b18",
  chrome: "#24221e",
  surface: "#312e28",
  surface_hover: "#38342d",
  border: "#423d34",
  text: "#ede7da",
  text_muted: "#a39b8c",
  accent: "#f2b33d",
  accent_text: "#1c1b18",
  upload: "#6fb7c9",
  success: "#7cc488",
  warning: "#e98a45",
  danger: "#f06a62",
  selection: "#55441d",
};

const NAMES = ["amy", "bob", "nightowl", "hifi_hermit", "", "someone with a long name"];

test("a name keeps its colour", () => {
  expect(nameColor("amy", DECK)).toBe(nameColor("amy", DECK));
  expect(nameColor("amy", DECK)).not.toBe(nameColor("bob", DECK));
});

test("names stay readable on every ground", () => {
  for (const name of NAMES) {
    const color = nameColor(name, DECK);
    expect(color).toBeDefined();
    for (const ground of [DECK.background, DECK.chrome, DECK.surface, DECK.selection]) {
      expect(contrast(color ?? "", ground), `${name} on ${ground}`).toBeGreaterThanOrEqual(4.5);
    }
  }
});

test("without a theme yet, names take the text colour", () => {
  expect(nameColor("amy", undefined)).toBeUndefined();
});
