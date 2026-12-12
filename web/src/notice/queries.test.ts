import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { afterEach, describe, expect, it, vi } from "vitest";

import { Gateway, type SocketLike } from "../ws/client.ts";
import { attachNoticeRefresh, noticeKeys } from "./queries.ts";

class Socket implements SocketLike {
  listeners = new Map<string, Set<(event: { data?: string }) => void>>();
  send() {}
  close() {
    this.emit("close");
  }
  addEventListener(type: string, handler: (event: { data?: string }) => void) {
    const listeners = this.listeners.get(type) ?? new Set();
    listeners.add(handler);
    this.listeners.set(type, listeners);
  }
  removeEventListener(
    type: string,
    handler: (event: { data?: string }) => void,
  ) {
    this.listeners.get(type)?.delete(handler);
  }
  emit(type: string, data?: string) {
    for (const handler of this.listeners.get(type) ?? []) handler({ data });
  }
  frame(data: unknown) {
    this.emit("message", JSON.stringify(data));
  }
}

const cleanups: (() => void)[] = [];
afterEach(() => {
  for (const cleanup of cleanups.splice(0)) cleanup();
});

/** A shown notice query, a gateway whose socket is not open yet, and the
 * bridge between them; `reads` counts the fetches of the notice. */
async function setup() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  let reads = 0;
  const observer = new QueryObserver(client, {
    queryKey: noticeKeys.active("ada", 1),
    queryFn: async () => {
      reads += 1;
      return null;
    },
    staleTime: Infinity,
  });
  cleanups.push(
    observer.subscribe(() => {}),
    () => client.clear(),
  );
  await vi.waitFor(() => expect(reads).toBe(1));
  const sockets: Socket[] = [];
  const gateway = new Gateway({
    open: () => {
      const socket = new Socket();
      sockets.push(socket);
      return socket;
    },
  });
  cleanups.push(() => gateway.stop());
  cleanups.push(
    attachNoticeRefresh(client, { userId: "ada", generation: 1 }, gateway),
  );
  gateway.start();
  return { reads: () => reads, socket: sockets[0]! };
}

describe("the notice's refresh", () => {
  it("reads the notice again on nt", async () => {
    const { reads, socket } = await setup();
    socket.emit("open");
    await vi.waitFor(() => expect(reads()).toBe(2));
    socket.frame({ op: "nt" });
    await vi.waitFor(() => expect(reads()).toBe(3));
  });

  it("reads it again once the gateway is (re)connected or resynced", async () => {
    const { reads, socket } = await setup();
    // A publish while the socket was down sent no frame to this tab.
    socket.emit("open");
    await vi.waitFor(() => expect(reads()).toBe(2));
    socket.frame({ op: "resync" });
    await vi.waitFor(() => expect(reads()).toBe(3));
  });
});
