// GEL-225: "Als ungelesen markieren" holds the open conversation unread,
// and "Rückgängig" after a mark read puts the positions back.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useEffect } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render } from "vitest-browser-react";

const sent = vi.hoisted(() => ({ api: vi.fn() }));
vi.mock("../api/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../api/client.ts")>()),
  api: sent.api,
}));

import { takeStamp } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import {
  readKey,
  useMarkManyRead,
  useMarkRead,
  useMarkUnread,
  type ReadState,
} from "./readState.ts";
import { SETTLE_MS, isUnreadHeld } from "./unreadHold.ts";

const row = (
  channel_id: string,
  read_order: number | null,
  unread_count: number,
  membership_at = "2026-10-01T00:00:00Z",
): ReadState => ({
  suppress_everyone: false,
  content_hidden: false,
  channel_id,
  server_id: "s",
  read_message_id: read_order === null ? null : `m${read_order}`,
  read_at: read_order === null ? null : "2026-12-01T10:00:00Z",
  read_order,
  membership_at,
  latest_order: 6,
  unread_count,
  mention_count: 0,
});

type Answer = (path: string, body: unknown) => unknown;
let answer: Answer;
let client: QueryClient;
const calls = (path: string) =>
  sent.api.mock.calls.filter(([called]) => called === path);

beforeEach(() => {
  useSession.setState({
    status: "authenticated",
    user: {
      id: "u1",
      email: "ada@example.com",
      name: "Ada",
      username: "ada",
      username_chosen: true,
      avatar_url: null,
      created_at: "2026-01-01T00:00:00.000Z",
      locale: "de",
    },
  });
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
  sent.api.mockReset();
  sent.api.mockImplementation(
    async (path: string, init: { body?: unknown } = {}) =>
      answer(path, init.body),
  );
  client = new QueryClient();
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

type Hooks = {
  markUnread: ReturnType<typeof useMarkUnread>;
  markMany: ReturnType<typeof useMarkManyRead>;
};
const hooks = {} as Hooks;

function Pane({
  messageId,
  atLatest,
}: {
  messageId: string;
  atLatest: boolean;
}) {
  useMarkRead("c1", messageId, atLatest, true);
  return null;
}

function Actions() {
  const markUnread = useMarkUnread();
  const markMany = useMarkManyRead();
  useEffect(() => {
    Object.assign(hooks, { markUnread, markMany });
  });
  return null;
}

const app = (pane: { messageId: string; atLatest: boolean } | null) => (
  <QueryClientProvider client={client}>
    <Actions />
    {pane ? <Pane {...pane} /> : null}
  </QueryClientProvider>
);

describe("a conversation marked unread", () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    answer = (path, body) =>
      path === "/channels/c1/unread"
        ? row("c1", 3, 3)
        : path === "/channels/c1/read"
          ? {
              ...row("c1", 6, 0),
              read_message_id:
                (body as { message_id?: string }).message_id ?? "m6",
            }
          : [];
    client.setQueryData(readKey(takeStamp()!), [row("c1", 6, 0)]);
  });

  it("is not read again while it stays at the end, but once it came back to it", async () => {
    const screen = await render(app({ messageId: "m6", atLatest: true }));
    await vi.advanceTimersByTimeAsync(600);
    expect(calls("/channels/c1/read")).toHaveLength(1);

    await hooks.markUnread("c1", "m4");
    expect(calls("/channels/c1/unread")).toEqual([
      ["/channels/c1/unread", { method: "PUT", body: { message_id: "m4" } }],
    ]);
    expect(client.getQueryData(readKey(takeStamp()!))).toMatchObject([
      { read_order: 3, unread_count: 3 },
    ]);
    // A new message at the end stays unread too.
    await screen.rerender(app({ messageId: "m7", atLatest: true }));
    await vi.advanceTimersByTimeAsync(10 * SETTLE_MS);
    expect(calls("/channels/c1/read")).toHaveLength(1);

    await screen.rerender(app({ messageId: "m7", atLatest: false }));
    await screen.rerender(app({ messageId: "m7", atLatest: true }));
    await vi.advanceTimersByTimeAsync(SETTLE_MS - 1);
    expect(calls("/channels/c1/read")).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(1 + 600);
    expect(calls("/channels/c1/read")).toEqual([
      expect.anything(),
      ["/channels/c1/read", { method: "PUT", body: { message_id: "m7" } }],
    ]);
  });

  it("is read as usual once the pane showed something else", async () => {
    const screen = await render(app({ messageId: "m6", atLatest: false }));
    await hooks.markUnread("c1", "m4");
    expect(isUnreadHeld("c1")).toBe(true);
    await screen.rerender(app(null));
    expect(isUnreadHeld("c1")).toBe(false);
    await screen.rerender(app({ messageId: "m6", atLatest: true }));
    await vi.advanceTimersByTimeAsync(600);
    expect(calls("/channels/c1/read")).toHaveLength(1);
  });

  it("ends with an explicit mark read", async () => {
    await render(app({ messageId: "m6", atLatest: true }));
    await hooks.markUnread("c1", "m4");
    expect(isUnreadHeld("c1")).toBe(true);
    await hooks.markMany({ channel: "c1" });
    expect(isUnreadHeld("c1")).toBe(false);
  });

  it("is not held when the request fails", async () => {
    await render(app({ messageId: "m6", atLatest: true }));
    answer = () => {
      throw new Error("offline");
    };
    await expect(hooks.markUnread("c1", "m4")).rejects.toThrow("offline");
    expect(isUnreadHeld("c1")).toBe(false);
  });
});

describe("Rückgängig after a mark read", () => {
  it("puts back the positions that moved, as they were", async () => {
    const stamp = takeStamp()!;
    client.setQueryData(readKey(stamp), [
      row("a", 2, 4),
      // Rejoined since this window counted: no position to go back to.
      row("b", 5, 1),
      // Already read: did not move.
      row("c", 6, 0),
    ]);
    answer = (path, body) => {
      if (path === "/messages/read-all")
        return [
          row("a", 6, 0),
          row("b", 6, 0, "2026-11-01T00:00:00Z"),
          row("c", 6, 0),
          // Not in this window's rows: not put back.
          row("d", 6, 0),
        ];
      if (path === "/messages/read-restore")
        return (
          body as { positions: { channel_id: string; read_order: number }[] }
        ).positions.map(({ channel_id, read_order }) =>
          row(channel_id, read_order, 6 - (read_order ?? 0)),
        );
      return [];
    };
    await render(app(null));

    const undo = await hooks.markMany({ all: "all" });
    expect(client.getQueryData(readKey(stamp))).toMatchObject([
      { channel_id: "a", unread_count: 0 },
      { channel_id: "b", unread_count: 0 },
      { channel_id: "c", unread_count: 0 },
    ]);
    await undo();
    expect(calls("/messages/read-restore")).toEqual([
      [
        "/messages/read-restore",
        {
          method: "PUT",
          body: {
            positions: [
              { channel_id: "a", read_order: 2 },
              { channel_id: "b", read_order: null },
            ],
          },
        },
      ],
    ]);
    // Behind what the window held: taken as it is.
    expect(client.getQueryData(readKey(stamp))).toMatchObject([
      { channel_id: "a", read_order: 2, unread_count: 4 },
      { channel_id: "b", read_order: null, unread_count: 6 },
      { channel_id: "c", read_order: 6, unread_count: 0 },
    ]);
  });

  it("reads the followed posts of a forum at once (GEL-272)", async () => {
    const post = (id: string, unread: number) => ({
      ...row(id, 6 - unread, unread),
      forum_id: "hilfe",
      title: id,
      following: true,
    });
    const stamp = takeStamp()!;
    client.setQueryData(readKey(stamp), [post("a", 2), row("spiele", 2, 4)]);
    answer = (path) => (path === "/forums/hilfe/read" ? [post("a", 0)] : []);
    await render(app(null));
    await hooks.markMany({ forum: "hilfe" });
    expect(calls("/forums/hilfe/read")).toEqual([
      ["/forums/hilfe/read", { method: "PUT" }],
    ]);
    expect(client.getQueryData(readKey(stamp))).toMatchObject([
      { channel_id: "a", forum_id: "hilfe", title: "a", unread_count: 0 },
      { channel_id: "spiele", unread_count: 4 },
    ]);
  });

  it("asks nothing when nothing moved", async () => {
    client.setQueryData(readKey(takeStamp()!), [row("a", 6, 0)]);
    answer = () => [];
    await render(app(null));
    const undo = await hooks.markMany({ server: "s" });
    await undo();
    expect(calls("/messages/read-restore")).toEqual([]);
  });
});
