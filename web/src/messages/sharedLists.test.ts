import { QueryClient } from "@tanstack/react-query";
import { beforeEach, expect, it } from "vitest";

import type { Gateway } from "../ws/client.ts";
import {
  attachSharedRefresh,
  sharedKey,
  type SharedKind,
  type SharedPage,
} from "./sharedLists.ts";
import type { Message } from "./types.ts";

type On = Pick<Gateway, "onEvent" | "onGap" | "onCaughtUp" | "onResync">;
type Heard = { [K in keyof On]: Parameters<On[K]>[0] };

const stamp = { userId: "u1", generation: 1 };
const author = { id: "u2", name: "Bea", avatar_url: null };
const sent = (id: string, change: Partial<Message> = {}): Message => ({
  id,
  channel_id: "c1",
  author,
  content: "hello",
  created_at: "2026-12-19T08:00:00Z",
  edited_at: null,
  attachments: [],
  reactions: [],
  mentions: [],
  mention_everyone: false,
  revision: 1,
  ...change,
});
const picture = {
  id: "f2",
  filename: "a.png",
  content_type: "image/png",
  size: 1,
};

let client: QueryClient;
const heard: Partial<Record<SharedKind, Heard>> = {};

beforeEach(() => {
  client = new QueryClient();
  for (const kind of ["media", "links"] as const) {
    const row = { message_id: "m1", author, created_at: "", url: "" };
    client.setQueryData<{ pages: SharedPage[] }>(sharedKey(stamp, "c1", kind), {
      pages: [{ rows: [row] }],
    });
    const on = (heard[kind] = {} as Heard);
    const listen =
      <K extends keyof On>(name: K) =>
      (listener: Heard[K]) => {
        on[name] = listener;
        return () => {};
      };
    attachSharedRefresh(client, stamp, "c1", kind, {
      onEvent: listen("onEvent"),
      onGap: listen("onGap"),
      onCaughtUp: listen("onCaughtUp"),
      onResync: listen("onResync"),
    });
  }
});

const isStale = (kind: SharedKind) =>
  client.getQueryState(sharedKey(stamp, "c1", kind))?.isInvalidated;
const event = (
  kind: SharedKind,
  t: "c" | "e" | "d",
  i: string,
  d?: Message,
  c = "c1",
) => heard[kind]!.onEvent({ op: "e", t, s: "s1", c, n: 1, i, d });

it.each<[string, SharedKind, () => void]>([
  ["the delete of a listed message", "media", () => event("media", "d", "m1")],
  [
    "the edit of a listed message",
    "links",
    () => event("links", "e", "m1", sent("m1")),
  ],
  [
    "a new message with a file",
    "media",
    () => event("media", "c", "m2", sent("m2", { attachments: [picture] })),
  ],
  [
    "a link put into an old message",
    "links",
    () =>
      event("links", "e", "m2", sent("m2", { content: "HTTPS://a.example" })),
  ],
  ["a gap", "media", () => heard.media!.onGap({ s: "s1", c: "c1" })],
  ["a (re)connect", "media", () => heard.media!.onCaughtUp()],
  ["a resync", "media", () => heard.media!.onResync()],
])("reads the list again on %s", (_, kind, happen) => {
  happen();
  expect(isStale(kind)).toBe(true);
});

it("leaves it alone on what changes nothing in it", () => {
  const link = { content: "https://a.example" };
  event("media", "c", "m2", sent("m2", link));
  event("media", "d", "m2");
  event("media", "d", "m1", undefined, "c2");
  event("links", "c", "m2", sent("m2", { attachments: [picture] }));
  heard.media!.onGap({ s: "s1", c: "c2" });
  expect(isStale("media")).toBe(false);
  expect(isStale("links")).toBe(false);
});
