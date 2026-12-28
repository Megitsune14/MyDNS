import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { connectLiveWs, useLiveStore } from "./live";

class FakeSocket {
  static opened: FakeSocket[] = [];
  onopen?: () => void;
  onclose?: () => void;
  onmessage?: (event: { data: string }) => void;
  closed = false;

  constructor(readonly url: string) {
    FakeSocket.opened.push(this);
  }

  close() {
    this.closed = true;
    this.onclose?.();
  }
}

beforeEach(() => {
  FakeSocket.opened = [];
  vi.useFakeTimers();
  vi.stubGlobal("WebSocket", FakeSocket);
  useLiveStore.setState({ queries: [], connected: false });
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

test("reconnects after the server closes the connection", () => {
  const stop = connectLiveWs();
  FakeSocket.opened[0].onopen?.();
  expect(useLiveStore.getState().connected).toBe(true);
  FakeSocket.opened[0].close();
  expect(useLiveStore.getState().connected).toBe(false);
  vi.advanceTimersByTime(3000);
  expect(FakeSocket.opened).toHaveLength(2);
  stop();
});

test("does not reconnect once stopped", () => {
  connectLiveWs()();
  vi.advanceTimersByTime(60_000);
  expect(FakeSocket.opened).toHaveLength(1);
});

test("stopping closes the connection opened by a reconnect", () => {
  const stop = connectLiveWs();
  FakeSocket.opened[0].close();
  vi.advanceTimersByTime(3000);
  stop();
  expect(FakeSocket.opened[1].closed).toBe(true);
  vi.advanceTimersByTime(60_000);
  expect(FakeSocket.opened).toHaveLength(2);
});

test("keeps query events and ignores other messages", () => {
  const stop = connectLiveWs();
  const [socket] = FakeSocket.opened;
  const query = { domain: "ads.example" };
  for (const data of ["not json", "null", '{"type":"other","data":{}}']) {
    socket.onmessage?.({ data });
  }
  expect(useLiveStore.getState().queries).toEqual([]);
  socket.onmessage?.({ data: JSON.stringify({ type: "query", data: query }) });
  expect(useLiveStore.getState().queries).toMatchObject([query]);
  stop();
});
