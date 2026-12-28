import { create } from "zustand";
import type { LiveEvent, LiveQuery } from "@mydns/shared";
import { getToken } from "@/api/http";

type FeedQuery = LiveQuery & { id: number };

let nextId = 0;

interface LiveStore {
  queries: FeedQuery[];
  connected: boolean;
  push: (query: LiveQuery) => void;
  setConnected: (connected: boolean) => void;
  clear: () => void;
}

export const useLiveStore = create<LiveStore>((set) => ({
  queries: [],
  connected: false,
  push: (query) =>
    set((state) => ({
      queries: [{ ...query, id: nextId++ }, ...state.queries].slice(0, 500),
    })),
  setConnected: (connected) => set({ connected }),
  clear: () => set({ queries: [] }),
}));

const isLiveQuery = (message: unknown): message is Extract<LiveEvent, { type: "query" }> =>
  typeof message === "object" &&
  message !== null &&
  "type" in message &&
  message.type === "query" &&
  "data" in message;

const parseMessage = (text: string): unknown => {
  try {
    return JSON.parse(text);
  } catch {
    return null;
  }
};

const RECONNECT_MS = 3000;

export const connectLiveWs = (): (() => void) => {
  let ws: WebSocket;
  let reconnectTimer: ReturnType<typeof setTimeout> | undefined;
  let stopped = false;

  const connect = () => {
    const token = getToken();
    const protocol = window.location.protocol === "https:" ? "wss:" : "ws:";
    const qs = token ? `?token=${encodeURIComponent(token)}` : "";
    ws = new WebSocket(`${protocol}//${window.location.host}/ws/live${qs}`);
    ws.onopen = () => {
      if (!stopped) useLiveStore.getState().setConnected(true);
    };
    ws.onclose = () => {
      if (stopped) return;
      useLiveStore.getState().setConnected(false);
      reconnectTimer = setTimeout(connect, RECONNECT_MS);
    };
    ws.onmessage = (event: MessageEvent<string>) => {
      const message = parseMessage(event.data);
      if (!stopped && isLiveQuery(message)) useLiveStore.getState().push(message.data);
    };
  };

  connect();
  return () => {
    stopped = true;
    clearTimeout(reconnectTimer);
    ws.close();
    useLiveStore.getState().setConnected(false);
  };
};
