// GEL-279: the DM list follows the messages its conversations get, from the
// events this viewer receives; the server orders it by the last message,
// after the pinned ones (GEL-282).

import { QueryClient } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { takeStamp } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";

import { applyChannelEvent } from "../messages/queries.ts";
import type { Message } from "../messages/types.ts";
import { cacheOpenedDm, dmKeys } from "./queries.ts";
import type { DirectMessage, LastMessage } from "./types.ts";

const USER = "u-ada";
const GENERATION = 0;
const list = dmKeys.list(USER, GENERATION);

const last = (id: string, created_at: string): LastMessage => ({
  id,
  author_id: "u-peer",
  excerpt: `text ${id}`,
  kind: "text",
  created_at,
});
const row = (id: string, lastMessage?: LastMessage): DirectMessage => ({
  id,
  kind: "dm",
  callable: true,
  created_at: "2026-12-01T00:00:00Z",
  peer: { id: `peer-${id}`, name: id, avatar_url: null },
  ...(lastMessage ? { last_message: lastMessage } : {}),
});
const message = (
  id: string,
  channel_id: string,
  part: Partial<Message> = {},
): Message => ({
  id,
  revision: 1,
  channel_id,
  author: { id: USER, name: "Ada", avatar_url: null },
  content: `neu ${id}`,
  created_at: "2026-12-21T12:00:00Z",
  edited_at: null,
  attachments: [],
  reactions: [],
  mentions: [],
  mention_everyone: false,
  ...part,
});

let client: QueryClient;
const event = (t: "c" | "e" | "d", channel: string, id: string, d?: Message) =>
  applyChannelEvent(client, USER, GENERATION, {
    t,
    c: channel,
    i: id,
    r: d?.revision ?? 2,
    d,
  });
const rows = () => client.getQueryData<DirectMessage[]>(list);
const stale = () => client.getQueryState(list)?.isInvalidated;

beforeEach(() => {
  client = new QueryClient();
  client.setQueryData<DirectMessage[]>(list, [
    row("dm-a", last("m-a", "2026-12-21T11:00:00Z")),
    row("dm-b", last("m-b", "2026-12-21T10:00:00Z")),
    row("dm-c"),
  ]);
});

describe("the DM list on a new message", () => {
  it("shows it in its conversation's row and moves the row to the top", () => {
    event("c", "dm-b", "m-new", message("m-new", "dm-b"));
    expect(rows()?.map((dm) => dm.id)).toEqual(["dm-b", "dm-a", "dm-c"]);
    expect(rows()?.[0]?.last_message).toEqual({
      id: "m-new",
      author_id: USER,
      excerpt: "neu m-new",
      kind: "text",
      created_at: "2026-12-21T12:00:00Z",
    });
  });

  it("gives a conversation without messages its first one", () => {
    event("c", "dm-c", "m-1", message("m-1", "dm-c", { content: "" }));
    expect(rows()?.[0]).toMatchObject({
      id: "dm-c",
      last_message: { id: "m-1", excerpt: "", kind: "text" },
    });
  });

  it("leaves the list alone for a server channel's message", () => {
    const before = rows();
    event("c", "channel-1", "m-x", message("m-x", "channel-1"));
    expect(rows()).toBe(before);
  });

  it("keeps a newer last message over one older than it", () => {
    const before = rows();
    event(
      "c",
      "dm-b",
      "m-old",
      message("m-old", "dm-b", { created_at: "2026-12-21T09:00:00Z" }),
    );
    expect(rows()).toBe(before);
  });
});

describe("the DM list on an edit", () => {
  it("shows the new text of the row's last message", () => {
    event(
      "e",
      "dm-a",
      "m-a",
      message("m-a", "dm-a", {
        content: "geändert",
        created_at: "2026-12-21T11:00:00Z",
        edited_at: "2026-12-21T12:30:00Z",
      }),
    );
    expect(rows()?.map((dm) => dm.id)).toEqual(["dm-a", "dm-b", "dm-c"]);
    expect(rows()?.[0]?.last_message).toEqual({
      ...last("m-a", "2026-12-21T11:00:00Z"),
      excerpt: "geändert",
    });
  });

  it("leaves the list alone for an edit of an older message", () => {
    const before = rows();
    event("e", "dm-a", "m-older", message("m-older", "dm-a"));
    expect(rows()).toBe(before);
  });
});

describe("the DM list on an event while it is being read", () => {
  // The answer to a read of the list, as the server wrote it before the
  // event (GEL-746).
  const reading = () => {
    const before = rows() ?? [];
    let answer: (list: DirectMessage[]) => void = () => undefined;
    const read = client.fetchQuery({
      queryKey: list,
      queryFn: () =>
        new Promise<DirectMessage[]>((resolve) => {
          answer = resolve;
        }),
    });
    return async (list = before) => {
      answer(list);
      await read;
    };
  };

  it("keeps the new message and its edit over the older answer", async () => {
    const answer = reading();
    event("c", "dm-b", "m-new", message("m-new", "dm-b"));
    event(
      "e",
      "dm-b",
      "m-new",
      message("m-new", "dm-b", { content: "besser" }),
    );
    await answer();
    expect(rows()?.map((dm) => dm.id)).toEqual(["dm-b", "dm-a", "dm-c"]);
    expect(rows()?.[0]?.last_message).toMatchObject({
      id: "m-new",
      excerpt: "besser",
    });
  });

  it("keeps what the answer has newer", async () => {
    const answer = reading();
    event("c", "dm-b", "m-new", message("m-new", "dm-b"));
    await answer([row("dm-b", last("m-newer", "2026-12-21T13:00:00Z"))]);
    expect(rows()?.[0]?.last_message?.id).toBe("m-newer");
  });
});

describe("the DM list on a delete", () => {
  it("reads the list again when the row's last message goes", () => {
    event("d", "dm-b", "m-b");
    expect(stale()).toBe(true);
  });

  it("leaves the list alone when another message goes", () => {
    event("d", "dm-b", "m-older");
    event("d", "channel-1", "m-a");
    expect(stale()).toBe(false);
  });
});

// GEL-282: pinned conversations lead the list, the most recently pinned
// first, wherever the client places a row itself.
describe("the DM list with pinned conversations", () => {
  const pinned = (dm: DirectMessage, at: string): DirectMessage => ({
    ...dm,
    pinned_at: at,
  });
  const ids = () => rows()?.map((dm) => dm.id);
  // What the server answered to pin, unpin or `POST /api/dms`.
  const answered = (dm: DirectMessage) =>
    cacheOpenedDm(client, takeStamp(), dm);

  afterEach(() => useSession.setState({ status: "unknown", user: null }));
  beforeEach(() => {
    useSession.setState({
      status: "authenticated",
      user: { id: USER, name: "Ada" } as never,
    });
    client.setQueryData<DirectMessage[]>(list, [
      pinned(row("dm-c"), "2026-12-20T00:00:00Z"),
      pinned(
        row("dm-b", last("m-b", "2026-12-21T10:00:00Z")),
        "2026-12-19T00:00:00Z",
      ),
      row("dm-a", last("m-a", "2026-12-21T11:00:00Z")),
      row("dm-d", last("m-d", "2026-12-21T09:00:00Z")),
    ]);
  });

  it("moves a conversation with a new message up only to below the pinned ones", () => {
    event("c", "dm-d", "m-new", message("m-new", "dm-d"));
    expect(ids()).toEqual(["dm-c", "dm-b", "dm-d", "dm-a"]);
  });

  it("keeps the pinned ones by when they were pinned on a new message", () => {
    event("c", "dm-b", "m-new", message("m-new", "dm-b"));
    expect(ids()).toEqual(["dm-c", "dm-b", "dm-a", "dm-d"]);
  });

  it("puts a newly pinned conversation first", () => {
    answered(
      pinned(
        row("dm-d", last("m-d", "2026-12-21T09:00:00Z")),
        "2026-12-21T12:00:00Z",
      ),
    );
    expect(ids()).toEqual(["dm-d", "dm-c", "dm-b", "dm-a"]);
  });

  it("puts an unpinned conversation back by its last message", () => {
    answered(row("dm-c"));
    expect(ids()).toEqual(["dm-b", "dm-a", "dm-d", "dm-c"]);
  });

  it("puts a reopened conversation back in its place, not on top", () => {
    answered(row("dm-e", last("m-e", "2026-12-21T10:30:00Z")));
    expect(ids()).toEqual(["dm-c", "dm-b", "dm-a", "dm-e", "dm-d"]);
  });
});
