import { describe, expect, it } from "vitest";

import {
  arrivedSince,
  confirmedPendingIds,
  encodeCursor,
  flattenPages,
  isContinued,
  olderCursor,
  stampOlder,
  readMarkOf,
  unreadAnchor,
  visibleMessages,
} from "./pages.ts";
import type { Message, MessagePage } from "./types.ts";

function msg(id: string, created = "2026-09-13T18:00:00.000Z"): Message {
  return {
    id,
    channel_id: "c1",
    author: { id: "u1", name: "Ada", avatar_url: null },
    content: id,
    created_at: created,
    edited_at: null,
    reactions: [],
    mentions: [],
    mention_everyone: false,
    attachments: [],
  };
}

describe("message pages", () => {
  it("flattens older pages in front of the newest batch", () => {
    const newest: MessagePage = {
      messages: [msg("b"), msg("c")],
      has_more: true,
    };
    const older: MessagePage = { messages: [msg("a")], has_more: false };
    expect(flattenPages([newest, older]).map((m) => m.id)).toEqual([
      "a",
      "b",
      "c",
    ]);
    expect(olderCursor(newest)).toBe(encodeCursor(msg("b")));
    expect(olderCursor(older)).toBeUndefined();
  });

  it("keeps paging after the oldest row was deleted from the page", () => {
    const stamped = stampOlder({
      messages: [msg("b"), msg("c")],
      has_more: true,
    });
    expect(olderCursor({ ...stamped, messages: [] })).toBe(
      encodeCursor(msg("b")),
    );
  });

  it("appends pending rows that are not already in a page", () => {
    const pages: MessagePage[] = [{ messages: [msg("a")], has_more: false }];
    const pending = [msg("tmp:1"), msg("a")];
    expect(visibleMessages(pages, pending).map((m) => m.id)).toEqual([
      "a",
      "tmp:1",
    ]);
    expect(confirmedPendingIds(pages, [msg("a"), msg("tmp:1")])).toEqual(["a"]);
  });

  it("does not show a confirmed overlay row next to the same GET id", () => {
    const real = msg("real-1");
    const pages: MessagePage[] = [{ messages: [real], has_more: false }];
    expect(visibleMessages(pages, [real]).map((m) => m.id)).toEqual(["real-1"]);
  });

  it("groups the same author inside a five-minute window", () => {
    const first = msg("a", "2026-09-13T18:00:00.000Z");
    const soon = {
      ...msg("b", "2026-09-13T18:03:00.000Z"),
    };
    const later = msg("c", "2026-09-13T18:06:00.000Z");
    const other = {
      ...msg("d", "2026-09-13T18:03:30.000Z"),
      author: { id: "u2", name: "Bob", avatar_url: null },
    };
    expect(isContinued(first, soon)).toBe(true);
    expect(isContinued(first, later)).toBe(false);
    expect(isContinued(first, other)).toBe(false);
    expect(isContinued(undefined, first)).toBe(false);
    const forward = { created_at: first.created_at };
    expect(isContinued(first, { ...soon, forward })).toBe(false);
    // A line the server wrote carries an author, but is nobody's (GEL-90).
    const line = { ...soon, system: { kind: "poll_ended", params: {} } };
    expect(isContinued(first, line)).toBe(false);
    expect(isContinued(line, { ...soon, id: "d" })).toBe(false);
  });

  it("starts a group when a webhook posts under another name (GEL-337)", () => {
    const posted = (id: string, name: string) => ({
      ...msg(id),
      author: { id: "w1", name, avatar_url: null, bot: true, webhook: true },
    });
    const build = posted("a", "Build");
    expect(isContinued(build, posted("b", "Build"))).toBe(true);
    expect(isContinued(build, posted("b", "Release"))).toBe(false);
  });
});

describe("unread anchor", () => {
  const rows = ["a", "b", "c", "d"].map((id, n) => ({
    ...msg(id),
    created_order: (n + 1) * 10,
  }));
  const read = (id: string, order?: number) => ({ id, order });

  it("opens at the first row after the last read one", () => {
    expect(unreadAnchor(rows, read("b"), true)).toEqual({
      kind: "row",
      index: 2,
    });
  });

  it("opens at the end when nothing is unread", () => {
    expect(unreadAnchor(rows, null, true)).toEqual({ kind: "end" });
    expect(unreadAnchor(rows, read("d"), true)).toEqual({ kind: "end" });
  });

  it("pages further while the last read message is not loaded", () => {
    expect(unreadAnchor(rows, read("x"), true)).toEqual({ kind: "older" });
    expect(unreadAnchor(rows, read("x", 5), true)).toEqual({ kind: "older" });
  });

  it("opens at the end when the last read message is gone for good", () => {
    expect(unreadAnchor(rows, read("x"), false)).toEqual({ kind: "end" });
  });

  it("finds the first unread row by order when the read one was deleted", () => {
    expect(unreadAnchor(rows, read("x", 25), true)).toEqual({
      kind: "row",
      index: 2,
    });
    expect(unreadAnchor(rows, read("x", 5), false)).toEqual({
      kind: "row",
      index: 0,
    });
    expect(unreadAnchor(rows, read("x", 45), true)).toEqual({ kind: "end" });
  });

  it("does not count an own message that is still being sent", () => {
    expect(unreadAnchor([...rows, msg("tmp:1")], read("d"), false)).toEqual({
      kind: "end",
    });
  });

  describe("without a read position since joining", () => {
    const timed = ["a", "b", "c", "d"].map((id, n) =>
      msg(id, `2026-09-13T18:0${n}:00.000Z`),
    );
    const since = (at: string) => ({ since: at });

    it("opens at the first row since the user joined", () => {
      expect(
        unreadAnchor(timed, since("2026-09-13T18:01:30.000Z"), true),
      ).toEqual({ kind: "row", index: 2 });
      expect(
        unreadAnchor(timed, since("2026-09-13T18:01:00.000Z"), false),
      ).toEqual({ kind: "row", index: 1 });
    });

    it("pages further while every loaded row is new", () => {
      expect(
        unreadAnchor(timed, since("2026-09-13T17:00:00.000Z"), true),
      ).toEqual({ kind: "older" });
      expect(
        unreadAnchor(timed, since("2026-09-13T17:00:00.000Z"), false),
      ).toEqual({ kind: "row", index: 0 });
    });

    it("opens at the end when nothing came since", () => {
      expect(
        unreadAnchor(timed, since("2026-09-13T19:00:00.000Z"), true),
      ).toEqual({ kind: "end" });
    });
  });
});

describe("read mark", () => {
  const row = {
    read_message_id: "m1",
    read_order: 10,
    read_at: "2026-09-13T18:00:00.000Z",
    membership_at: "2026-09-01T00:00:00.000Z",
  };

  it("is the last read message", () => {
    expect(readMarkOf(row, 2)).toEqual({ id: "m1", order: 10 });
  });

  it("is nothing when nothing is unread", () => {
    expect(readMarkOf(row, 0)).toBeNull();
    expect(readMarkOf(undefined, 3)).toBeNull();
  });

  it("is the time of joining without a read position since then", () => {
    const fresh = { ...row, read_message_id: null, read_order: null };
    expect(readMarkOf({ ...fresh, read_at: null }, 3)).toEqual({
      since: "2026-09-01T00:00:00.000Z",
    });
    // Read before leaving and joining again: the server counts from joining.
    expect(
      readMarkOf({ ...row, membership_at: "2026-09-20T00:00:00.000Z" }, 3),
    ).toEqual({ since: "2026-09-20T00:00:00.000Z" });
  });
});

describe("arrivals while scrolled up", () => {
  const from = (id: string, author: string) => ({
    ...msg(id),
    author: { id: author, name: author, avatar_url: null },
  });

  it("counts what others wrote below the row the reader left", () => {
    const rows = [
      from("a", "ada"),
      from("b", "bo"),
      from("c", "me"),
      from("d", "bo"),
      from("tmp:1", "me"),
    ];
    expect(arrivedSince(rows, "a", "me")).toBe(2);
    expect(arrivedSince(rows, "d", "me")).toBe(0);
    expect(arrivedSince(rows, "gone", "me")).toBe(0);
  });
});
