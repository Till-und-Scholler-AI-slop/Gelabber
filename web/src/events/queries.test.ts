import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

const server = vi.hoisted(() => ({ api: vi.fn() }));
vi.mock("../api/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../api/client.ts")>()),
  api: server.api,
}));

import { ApiError } from "../api/client.ts";
import type { ChatEvent } from "../ws/protocol.ts";
import { listEvents } from "./api.ts";
import { attachEventsRefresh, eventsKey } from "./queries.ts";

const stamp = { userId: "u1", generation: 1 };
let client: QueryClient;
let stop: () => void;
let on: {
  event: (event: ChatEvent) => void;
  gap: (gap: { s: string; c?: string }) => void;
  ready: () => void;
  resync: () => void;
};

beforeEach(async () => {
  server.api.mockReset();
  server.api.mockResolvedValue({ events: [] });
  client = new QueryClient();
  const observer = new QueryObserver(client, {
    queryKey: eventsKey(stamp, "s1"),
    queryFn: () => listEvents("s1"),
    staleTime: Infinity,
  });
  const offObserver = observer.subscribe(() => {});
  on = {
    event: () => {},
    gap: () => {},
    ready: () => {},
    resync: () => {},
  };
  const offGateway = attachEventsRefresh(client, stamp, "s1", {
    onEvent: (listener) => ((on.event = listener), () => {}),
    onGap: (listener) => ((on.gap = listener), () => {}),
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

const change = (more: object) =>
  ({ op: "e", t: "e", s: "s1", ...more }) as unknown as ChatEvent;

it.each<[string, () => void]>([
  ["a change of the events", () => on.event(change({ d: { k: "ev" } }))],
  // A role or a channel's access: it may hide or show an event.
  ["a change of the server", () => on.event(change({ d: { k: "u" } }))],
  ["a (re)connect", () => on.ready()],
  ["a resync", () => on.resync()],
])("reads the events again on %s", async (_, happen) => {
  happen();
  await vi.waitFor(() => expect(server.api).toHaveBeenCalledTimes(2));
});

it("leaves them alone on messages, joins, profiles and other servers", () => {
  on.event(change({ t: "c", c: "c1", d: {} }));
  on.event(change({ t: "c", d: { k: "j" } }));
  on.event(change({ d: { k: "m" } }));
  on.event(change({ s: "s2", d: { k: "ev" } }));
  expect(client.isFetching()).toBe(0);
});

it("knows no events on a v0.31 server, and any other failure is one", async () => {
  server.api.mockRejectedValueOnce(new ApiError("not_found", 404, "not_found"));
  expect(await listEvents("s1")).toBeNull();
  server.api.mockRejectedValueOnce(new ApiError("internal", 500, "internal"));
  await expect(listEvents("s1")).rejects.toThrow();
});
