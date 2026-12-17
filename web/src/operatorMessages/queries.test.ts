import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { afterEach, describe, expect, it, vi } from "vitest";

import { Gateway, type SocketLike } from "../ws/client.ts";
import type { OperatorInbox } from "./inbox.ts";
import { attachOperatorInboxRefresh, operatorInboxKey } from "./queries.ts";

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

const stamp = { userId: "ada", generation: 1 };

/** A shown inbox, a gateway whose socket is not open yet, and the bridge
 * between them; `reads` counts the fetches of the inbox, `arrived` what it
 * hands on to be announced. */
async function setup() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  let reads = 0;
  const observer = new QueryObserver(client, {
    queryKey: operatorInboxKey(stamp),
    queryFn: async (): Promise<OperatorInbox> => {
      reads += 1;
      return {
        instance: "gelabber.example",
        contact: null,
        unread: reads - 1,
        messages: [],
      };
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
  const arrived = vi.fn();
  cleanups.push(attachOperatorInboxRefresh(client, stamp, gateway, arrived));
  gateway.start();
  return { reads: () => reads, socket: sockets[0]!, arrived };
}

// GEL-191: the gateway says when the official messages changed.
describe("the official messages' refresh", () => {
  it("reads them again on om, and hands a new one on once read", async () => {
    const { reads, socket, arrived } = await setup();
    socket.emit("open");
    await vi.waitFor(() => expect(reads()).toBe(2));
    // Another device read them: nothing to announce.
    socket.frame({ op: "om" });
    await vi.waitFor(() => expect(reads()).toBe(3));
    expect(arrived).not.toHaveBeenCalled();
    const m = {
      id: "m1",
      content: "Hallo",
      created_at: "2026-12-16T10:00:00Z",
    };
    socket.frame({ op: "om", m });
    await vi.waitFor(() => expect(arrived).toHaveBeenCalledOnce());
    expect(reads()).toBe(4);
    // With the inbox as it is now, so the count already holds it.
    expect(arrived).toHaveBeenCalledWith(
      m,
      expect.objectContaining({ instance: "gelabber.example", unread: 3 }),
    );
  });

  it("announces nothing for a message it cannot read", async () => {
    const { reads, socket, arrived } = await setup();
    socket.emit("open");
    await vi.waitFor(() => expect(reads()).toBe(2));
    socket.frame({ op: "om", m: { id: "m1" } });
    await vi.waitFor(() => expect(reads()).toBe(3));
    expect(arrived).not.toHaveBeenCalled();
  });

  it("reads them again once the gateway is (re)connected or resynced", async () => {
    const { reads, socket } = await setup();
    // One that arrived while the socket was down sent no frame here.
    socket.emit("open");
    await vi.waitFor(() => expect(reads()).toBe(2));
    socket.frame({ op: "resync" });
    await vi.waitFor(() => expect(reads()).toBe(3));
  });
});
