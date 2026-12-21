import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { BROWSE_SAFETY_TIMEOUT_MS, NO_OUTCOME } from "./browses";
import { emptyState } from "./reducer";
import { SeekSocket } from "./socket";
import type { ServerMessage } from "./types";

class FakeWebSocket {
  static readonly OPEN = 1;
  static opened: FakeWebSocket[] = [];
  readyState = FakeWebSocket.OPEN;
  sent: unknown[] = [];
  onmessage: ((message: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;

  constructor() {
    FakeWebSocket.opened.push(this);
  }

  send(text: string) {
    this.sent.push(JSON.parse(text));
  }

  close() {}

  deliver(message: ServerMessage) {
    this.onmessage?.({ data: JSON.stringify(message) });
  }
}

const hello: ServerMessage = {
  type: "Hello",
  data: { version: 1, search_range: 1, state: emptyState(), capabilities: { store: false, mcp: false } },
};

const browseOfBob = { type: "Command", data: { type: "BrowseUser", data: "bob" } };

describe("SeekSocket browses", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    FakeWebSocket.opened = [];
    vi.stubGlobal("WebSocket", FakeWebSocket);
    vi.stubGlobal("location", { protocol: "http:", host: "seekd.test" });
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  function attached(): SeekSocket {
    const socket = new SeekSocket("token");
    socket.start();
    FakeWebSocket.opened[0]!.deliver(hello);
    return socket;
  }

  it("asks again for a browse still loading after reconnecting", () => {
    const socket = attached();
    socket.browse("bob");
    FakeWebSocket.opened[0]!.onclose?.();
    vi.advanceTimersByTime(1000);
    const second = FakeWebSocket.opened[1]!;

    second.deliver(hello);

    expect(second.sent).toEqual([browseOfBob]);
    second.deliver({ type: "Event", data: { type: "BrowseResult", data: { username: "bob", folders: [] } } });
    expect(socket.getSnapshot().state.browses["bob"]).toEqual({ type: "Loaded", data: [] });
    socket.close();
  });

  it("does not ask again on a second hello over the same connection", () => {
    const socket = attached();
    socket.browse("bob");

    FakeWebSocket.opened[0]!.deliver(hello);

    expect(FakeWebSocket.opened[0]!.sent).toEqual([browseOfBob]);
    socket.close();
  });

  it("fails a browse that never hears back", () => {
    const socket = attached();
    socket.browse("bob");

    vi.advanceTimersByTime(BROWSE_SAFETY_TIMEOUT_MS + 5000);

    expect(socket.getSnapshot().state.browses["bob"]).toEqual({ type: "Failed", data: NO_OUTCOME });
    socket.close();
  });
});
