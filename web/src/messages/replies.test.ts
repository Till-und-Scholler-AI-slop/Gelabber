import { QueryClient, type InfiniteData } from "@tanstack/react-query";
import { beforeEach, describe, expect, it } from "vitest";

import { useSession } from "../auth/store.ts";
import { loadDraft } from "./drafts.ts";
import { isContinued, refreshReplies } from "./pages.ts";
import { applyMessageDeleted, applyMessageEdited } from "./queries.ts";
import {
  refreshReplyTarget,
  setReplyNotify,
  setReplyTarget,
} from "./replyTarget.ts";
import {
  REPLY_EXCERPT_MAX,
  asReply,
  replyExcerpt,
  replyTo,
  type Message,
  type MessagePage,
} from "./types.ts";

function msg(id: string, extra: Partial<Message> = {}): Message {
  return {
    id,
    channel_id: "c1",
    author: { id: "u1", name: "Ada", avatar_url: null },
    content: id,
    created_at: "2026-10-16T18:00:00.000Z",
    edited_at: null,
    reactions: [],
    mentions: [],
    mention_everyone: false,
    attachments: [],
    ...extra,
  };
}

const target = (channelId: string) => loadDraft("me", channelId).reply;

beforeEach(() => {
  useSession.setState({
    status: "authenticated",
    user: {
      id: "me",
      email: "me@example.com",
      name: "Ich",
      username: "ich",
      username_chosen: true,
      avatar_url: null,
      created_at: "2026-01-01T00:00:00.000Z",
      locale: "de",
    },
  });
  setReplyTarget("c1", null);
});

describe("replies", () => {
  it("cuts the excerpt like the server", () => {
    expect(replyExcerpt("hallo\n  welt")).toBe("hallo welt");
    const long = replyExcerpt("ä".repeat(REPLY_EXCERPT_MAX + 3));
    expect(Array.from(long)).toHaveLength(REPLY_EXCERPT_MAX + 1);
    expect(long.endsWith("…")).toBe(true);
  });

  it("keeps spoilers hidden and mention tokens whole, like the server", () => {
    expect(replyExcerpt("sag ||Snape stirbt|| nicht")).toBe("sag ▒▒▒ nicht");
    expect(replyExcerpt("a || b")).toBe("a || b");
    expect(replyExcerpt("||x|| und ||y")).toBe("▒▒▒ und ||y");
    const id = "<@00000000-0000-0000-0000-000000000001>";
    const cut = replyExcerpt(`${"a".repeat(REPLY_EXCERPT_MAX - 10)} ${id} x`);
    expect(cut).not.toContain("<@");
    expect(cut.endsWith("…")).toBe(true);
  });

  it("ends the composer's reply when the original is deleted", () => {
    setReplyTarget("c1", msg("o", { content: "alt" }));
    refreshReplyTarget("me", "c1", "other", null);
    expect(target("c1")?.original.id).toBe("o");
    refreshReplyTarget("me", "c1", "o", msg("o", { content: "neu" }));
    expect(target("c1")?.original.excerpt).toBe("neu");
    refreshReplyTarget("me", "c1", "o", null);
    expect(target("c1")).toBeUndefined();
  });

  it("keeps the reply bar's notify switch while the original changes (GEL-228)", () => {
    setReplyTarget("c1", msg("o", { content: "alt" }), false);
    expect(target("c1")?.notify).toBe(false);
    refreshReplyTarget("me", "c1", "o", msg("o", { content: "neu" }));
    expect(target("c1")).toMatchObject({
      notify: false,
      original: { excerpt: "neu" },
    });
    setReplyNotify("c1", true);
    expect(target("c1")?.notify).toBe(true);
    setReplyNotify("c2", true);
    expect(target("c2")).toBeUndefined();
  });

  it("builds the optimistic preview from the original", () => {
    expect(
      replyTo(
        msg("o", {
          content: "frage",
          attachments: [
            { id: "f", filename: "a.pdf", content_type: "x", size: 1 },
          ],
        }),
      ),
    ).toEqual({
      id: "o",
      deleted: false,
      author: { id: "u1", name: "Ada" },
      excerpt: "frage",
      has_attachment: true,
      has_gif: false,
    });
  });

  it("accepts only usable wire replies", () => {
    expect(asReply(null)).toBeNull();
    expect(asReply({ deleted: true })).toBeNull();
    expect(asReply({ id: "o", deleted: true, excerpt: "x" })).toEqual({
      id: "o",
      deleted: true,
    });
    expect(asReply({ id: "o", deleted: true, unavailable: true })).toEqual({
      id: "o",
      deleted: true,
      unavailable: true,
    });
    const author = { id: "w1", name: "CI", bot: true, webhook: true };
    expect(asReply({ id: "o", deleted: false, author })?.author).toEqual(
      author,
    );
    expect(asReply({ id: "o", deleted: false })).toMatchObject({
      excerpt: "",
      has_attachment: false,
    });
  });

  it("starts a new group with a reply", () => {
    const first = msg("a");
    expect(isContinued(first, msg("b"))).toBe(true);
    expect(isContinued(first, msg("b", { reply: replyTo(first) }))).toBe(false);
  });

  it("follows an edit or delete of the original", () => {
    const original = msg("o", { content: "alt" });
    const reply = msg("r", { reply: replyTo(original) });
    const other: MessagePage = { messages: [msg("x")], has_more: false };
    const pages: MessagePage[] = [
      { messages: [original, reply], has_more: true },
      other,
    ];
    const edited = refreshReplies(pages, "o", { ...original, content: "neu" });
    expect(edited[0]!.messages[1]!.reply?.excerpt).toBe("neu");
    expect(edited[1]).toBe(other);
    const deleted = refreshReplies(edited, "o", null);
    expect(deleted[0]!.messages[1]!.reply).toEqual({ id: "o", deleted: true });
  });

  it("updates the previews in search hits and the jump-to context", () => {
    const client = new QueryClient();
    const original = msg("o", { content: "alt" });
    const reply = msg("r", { reply: replyTo(original) });
    const searchKey = ["user", "me", 1, "message-search", "c1", "alt"];
    const wideKey = ["user", "me", 1, "message-search", "wide", "s1", "alt"];
    const contextKey = ["user", "me", 1, "message-context", "c1", "r"];
    for (const key of [searchKey, wideKey])
      client.setQueryData<InfiniteData<MessagePage>>(key, {
        pages: [{ messages: [reply], has_more: false }],
        pageParams: [undefined],
      });
    client.setQueryData(contextKey, {
      pages: [{ messages: [original, reply] }],
      pageParams: [{ around: "r" }],
    });
    applyMessageEdited(client, "me", 1, "c1", { ...original, content: "neu" });
    const hit = (key = searchKey) =>
      client.getQueryData<InfiniteData<MessagePage>>(key)!.pages[0]!
        .messages[0]!.reply;
    const context = () =>
      client.getQueryData<InfiniteData<{ messages: Message[] }>>(contextKey)!
        .pages[0]!.messages[1]!.reply;
    expect(hit()?.excerpt).toBe("neu");
    expect(hit(wideKey)?.excerpt).toBe("neu");
    expect(context()?.excerpt).toBe("neu");
    applyMessageDeleted(client, "me", 1, "c1", "o");
    expect(hit()).toEqual({ id: "o", deleted: true });
    expect(hit(wideKey)).toEqual({ id: "o", deleted: true });
    expect(context()).toEqual({ id: "o", deleted: true });
  });
});
