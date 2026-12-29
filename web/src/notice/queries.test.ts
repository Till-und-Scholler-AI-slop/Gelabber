import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeGateway } from "../ws/socket.testing.ts";
import { attachNoticeRefresh, noticeKeys } from "./queries.ts";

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
  const { gateway, sockets } = fakeGateway();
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
