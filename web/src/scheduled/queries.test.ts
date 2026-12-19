import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

const server = vi.hoisted(() => ({ api: vi.fn() }));
vi.mock("../api/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../api/client.ts")>()),
  api: server.api,
}));

import { ApiError } from "../api/client.ts";
import type { AccountFrame } from "../ws/protocol.ts";
import { listScheduled } from "./api.ts";
import { attachScheduledRefresh, scheduledKey } from "./queries.ts";

const stamp = { userId: "u1", generation: 1 };
let client: QueryClient;
let stop: () => void;
let on: {
  account: (frame: AccountFrame) => void;
  ready: () => void;
  resync: () => void;
};

beforeEach(async () => {
  server.api.mockReset();
  server.api.mockResolvedValue({ messages: [] });
  client = new QueryClient();
  const observer = new QueryObserver(client, {
    queryKey: scheduledKey(stamp),
    queryFn: () => listScheduled(),
    staleTime: Infinity,
  });
  const offObserver = observer.subscribe(() => {});
  on = { account: () => {}, ready: () => {}, resync: () => {} };
  const offGateway = attachScheduledRefresh(client, stamp, {
    onAccount: (listener) => ((on.account = listener), () => {}),
    onReady: (listener) => ((on.ready = listener), () => {}),
    onResync: (listener) => ((on.resync = listener), () => {}),
  });
  stop = () => {
    offGateway();
    offObserver();
    client.clear();
  };
  await vi.waitFor(() => expect(observer.getCurrentResult().data).toEqual([]));
});
afterEach(() => stop());

it.each<[string, () => void]>([
  ["the account frame `sc`", () => on.account({ op: "sc" })],
  ["a (re)connect", () => on.ready()],
  ["a resync", () => on.resync()],
])("reads the list again on %s", async (_, happen) => {
  happen();
  await vi.waitFor(() => expect(server.api).toHaveBeenCalledTimes(2));
});

it("leaves the list alone on other account frames", () => {
  on.account({ op: "bl" });
  expect(client.isFetching()).toBe(0);
});

// Remove in v0.24.
it("has no list on a server before v0.23, and an error otherwise", async () => {
  server.api.mockRejectedValue(new ApiError("not_found", 404, "Not found."));
  await expect(listScheduled()).resolves.toBeNull();
  server.api.mockRejectedValue(new ApiError("internal", 500, "Broken."));
  await expect(listScheduled()).rejects.toThrow("Broken.");
});
