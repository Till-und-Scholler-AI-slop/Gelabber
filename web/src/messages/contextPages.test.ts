import { describe, expect, it } from "vitest";
import {
  CONTEXT_SIDE,
  aroundPage,
  contextRows,
  newerPage,
  olderPage,
} from "./contextPages.ts";
import { encodeCursor } from "./pages.ts";
import type { Message } from "./types.ts";

const msg = (i: number): Message => ({
  id: `m${i}`,
  channel_id: "c1",
  author: { id: "u1", name: "Ada", avatar_url: null },
  content: `Nachricht ${i}`,
  created_at: new Date(Date.UTC(2026, 10, 27, 18, 0, i)).toISOString(),
  edited_at: null,
  attachments: [],
  reactions: [],
  mentions: [],
  mention_everyone: false,
});
const rows = (from: number, to: number) =>
  Array.from({ length: to - from + 1 }, (_, i) => msg(from + i));

describe("context pages", () => {
  it("reads on both ways from a context with full sides", () => {
    // 30 before m100, m100 and 30 after it: there may be more either way.
    const page = aroundPage(rows(70, 130), "m100", "B", "A");
    expect(page.older).toEqual({ before: "B" });
    expect(page.newer).toEqual({ after: "A" });
  });

  it("ends a side the server answered with fewer rows than it takes", () => {
    // Nothing older than m0, and m5 is the newest message.
    const page = aroundPage(rows(0, 5), "m3", "B", "A");
    expect(page.older).toBeUndefined();
    expect(page.newer).toBeUndefined();
    const short = aroundPage(rows(0, 3 + CONTEXT_SIDE), "m3", "B", "A");
    expect(short.older).toBeUndefined();
    expect(short.newer).toEqual({ after: "A" });
  });

  it("pages older until the server has no more, naming the page below", () => {
    const more = olderPage({ messages: rows(20, 69), has_more: true }, "x|m70");
    expect(more.older).toEqual({ before: encodeCursor(msg(20)) });
    expect(more.newer).toEqual({ after: encodeCursor(msg(69)) });
    const last = olderPage({ messages: rows(0, 19), has_more: false }, "y");
    expect(last.older).toBeUndefined();
  });

  it("reads on below an empty older page at the row it was asked above", () => {
    const empty = olderPage({ messages: [], has_more: false }, "2026|m70");
    expect(empty.older).toBeUndefined();
    expect(empty.newer).toEqual({ around: "m70" });
  });

  it("pages newer until the newest message is there", () => {
    const more = newerPage(
      { messages: rows(131, 180), has_more: true },
      "x|m130",
    );
    expect(more.newer).toEqual({ after: encodeCursor(msg(180)) });
    expect(more.older).toEqual({ before: encodeCursor(msg(131)) });
    const last = newerPage({ messages: rows(181, 190), has_more: false }, "z");
    expect(last.newer).toBeUndefined();
  });

  it("lists each row once, in page order", () => {
    expect(
      contextRows([
        { messages: [] },
        { messages: rows(0, 2) },
        { messages: rows(2, 4) },
      ]).map((message) => message.id),
    ).toEqual(["m0", "m1", "m2", "m3", "m4"]);
  });
});
