import { describe, expect, it } from "vitest";
import { granted, initialChoices, safeRedirect, toggle } from "./oauth";

describe("the consent checkboxes", () => {
  it("always grant read and only offer what the app asked for", () => {
    const choices = initialChoices(["read", "download"]);
    expect(choices.map(({ scope, checked, disabled }) => [scope, checked, disabled])).toEqual([
      ["read", true, true],
      ["chat", false, true],
      ["download", true, false],
    ]);
    expect(granted(choices)).toEqual(["read", "download"]);
  });

  it("let a requested scope be unchecked but never read or an unrequested one", () => {
    let choices = initialChoices(["read", "chat"]);
    choices = toggle(choices, "chat", false);
    choices = toggle(choices, "read", false);
    choices = toggle(choices, "download", true);
    expect(granted(choices)).toEqual(["read"]);
  });
});

describe("safeRedirect", () => {
  it("allows web and loopback addresses only", () => {
    expect(safeRedirect("https://claude.ai/cb?code=x")).toBe("https://claude.ai/cb?code=x");
    expect(safeRedirect("http://127.0.0.1:3000/cb")).toBe("http://127.0.0.1:3000/cb");
    expect(safeRedirect("javascript:alert(1)")).toBeNull();
    expect(safeRedirect("data:text/html,hi")).toBeNull();
    expect(safeRedirect("not a url")).toBeNull();
  });
});
