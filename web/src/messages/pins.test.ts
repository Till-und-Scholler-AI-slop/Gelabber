import { QueryClient } from "@tanstack/react-query";
import { beforeEach, expect, it } from "vitest";

import type { Gateway } from "../ws/client.ts";
import { attachPinsRefresh, pinsKey, type Pins } from "./pins.ts";
import type { Message } from "./types.ts";

type On = Pick<
  Gateway,
  "onPin" | "onEvent" | "onGap" | "onCaughtUp" | "onResync"
>;
type Heard = { [K in keyof On]: Parameters<On[K]>[0] };

const stamp = { userId: "u1", generation: 1 };
const key = pinsKey(stamp, "c1");
let client: QueryClient;
let heard: Heard;

beforeEach(() => {
  client = new QueryClient();
  client.setQueryData<Pins>(key, {
    pins: [
      { message: { id: "m1" } as Message, pinned_at: "2026-12-19T08:00:00Z" },
    ],
    unseen: false,
  });
  heard = {} as Heard;
  const listen =
    <K extends keyof On>(name: K) =>
    (listener: Heard[K]) => {
      heard[name] = listener;
      return () => {};
    };
  attachPinsRefresh(client, stamp, "c1", {
    onPin: listen("onPin"),
    onEvent: listen("onEvent"),
    onGap: listen("onGap"),
    onCaughtUp: listen("onCaughtUp"),
    onResync: listen("onResync"),
  });
});

const isStale = () => client.getQueryState(key)?.isInvalidated;
const event = (t: "c" | "e" | "d", c: string, i: string) =>
  heard.onEvent({ op: "e", t, s: "s1", c, n: 1, i });
const pin = (c: string) =>
  heard.onPin({ op: "pin", s: "s1", c, m: "m2", on: true });

it.each<[string, () => void]>([
  ["the live frame `pin`", () => pin("c1")],
  ["the edit of a pinned message", () => event("e", "c1", "m1")],
  ["the delete of a pinned message", () => event("d", "c1", "m1")],
  ["a gap", () => heard.onGap({ s: "s1", c: "c1" })],
  ["a (re)connect", () => heard.onCaughtUp()],
  ["a resync", () => heard.onResync()],
])("reads the pins again on %s", (_, happen) => {
  happen();
  expect(isStale()).toBe(true);
});

it("leaves them alone on what changes none of them", () => {
  pin("c2");
  event("e", "c1", "m2");
  event("c", "c1", "m3");
  event("d", "c2", "m1");
  expect(isStale()).toBe(false);
});
