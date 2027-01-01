import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fakeGateway } from "../ws/socket.testing.ts";
import { attachOperatorRefresh, operatorKeys } from "./queries.ts";

const cleanups: (() => void)[] = [];
afterEach(() => {
  for (const cleanup of cleanups.splice(0)) cleanup();
});

/** A shown overview, a gateway whose socket is open, and the bridge
 * between them; `reads` counts the fetches of the overview. */
async function setup() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  let reads = 0;
  const observer = new QueryObserver(client, {
    queryKey: operatorKeys.overview("lena", 1),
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
  // The first read has landed, so a later one is a refetch.
  await vi.waitFor(() =>
    expect(observer.getCurrentResult().isSuccess).toBe(true),
  );
  const { gateway, sockets } = fakeGateway();
  cleanups.push(() => gateway.stop());
  cleanups.push(
    attachOperatorRefresh(client, { userId: "lena", generation: 1 }, gateway),
  );
  gateway.start();
  const socket = sockets[0]!;
  socket.emit("open");
  // A report filed while the socket was down sent no frame to this tab.
  await vi.waitFor(() => expect(reads).toBe(2));
  return { reads: () => reads, socket };
}

describe("the operator overview's refresh", () => {
  it("reads the overview again on oc", async () => {
    const { reads, socket } = await setup();
    socket.frame({ op: "oc" });
    await vi.waitFor(() => expect(reads()).toBe(3));
  });
});
