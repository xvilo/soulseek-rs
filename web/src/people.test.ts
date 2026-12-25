import { describe, expect, it } from "vitest";
import { applyEvent, emptyState } from "./api/reducer";
import { groupMembers, initials, knownUser, pictureType, roomsWith } from "./people";

const stats = { avg_speed: 5, upload_num: 1, unknown: 0, files: 12, dirs: 3 };

describe("knownUser", () => {
  it("falls back on what a room says about its members", () => {
    let state = emptyState();
    for (const room of ["vinyl", "jazz"]) {
      state = applyEvent(state, {
        type: "RoomJoined",
        data: { room, members: [{ username: "erin", status: "Away", stats }] },
      });
    }
    expect(roomsWith(state, "erin")).toEqual(["jazz", "vinyl"]);
    expect(knownUser(state, "erin")).toEqual({ status: "Away", privileged: false, stats });
    state = applyEvent(state, { type: "UserStatus", data: { username: "erin", status: "Online", privileged: true } });
    expect(knownUser(state, "erin")).toEqual({ status: "Online", privileged: true, stats });
    expect(knownUser(state, "nobody")).toBeNull();
  });
});

describe("groupMembers", () => {
  it("puts online first, sorts names and leaves out empty groups", () => {
    const member = (username: string, status: "Online" | "Away") => ({ username, status, stats });
    expect(groupMembers([member("bob", "Away"), member("eve", "Online"), member("Amy", "Online")])).toEqual([
      { status: "Online", usernames: ["Amy", "eve"] },
      { status: "Away", usernames: ["bob"] },
    ]);
  });
});

describe("initials", () => {
  it("takes up to two letters", () => {
    expect(["dj shadow", "nicotine", "x", "__bob_ross", ""].map(initials)).toEqual(["DS", "NI", "X", "BR", "?"]);
  });
});

describe("pictureType", () => {
  it("knows pictures by their first bytes and refuses the rest", () => {
    expect(pictureType([0x89, 0x50, 0x4e, 0x47, 0])).toBe("image/png");
    expect(pictureType([0x52, 0x49, 0x46, 0x46, 0, 0, 0, 0, 0x57, 0x45, 0x42, 0x50])).toBe("image/webp");
    expect(pictureType(Array.from("<svg onload=1>", (c) => c.charCodeAt(0)))).toBeNull();
    expect(pictureType([])).toBeNull();
  });
});
