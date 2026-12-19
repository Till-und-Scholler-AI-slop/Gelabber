import {
  MutationObserver,
  QueryClient,
  type InfiniteData,
} from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { login, resetSessionForTests } from "../auth/session.ts";
import { takeStamp } from "../auth/scope.ts";
import { clearToasts, useToasts } from "../components/toasts.ts";
import { setLocale } from "../i18n/locale.ts";
import { applyChannelEvent, messageQueryOptions } from "./queries.ts";
import {
  displayedReactions,
  reactionMutationOptions,
  reactorNames,
  reactorsOf,
  removalMutationOptions,
} from "./reactions.ts";
import type { Message, MessagePage } from "./types.ts";

const user = {
  id: "me",
  name: "Ada",
  username: "ada",
  username_chosen: true,
  email: "ada@test.invalid",
  locale: "de",
  avatar_url: null,
  created_at: "2026-10-05T00:00:00Z",
};
const row = (
  revision: number,
  content = "text",
  reactions: Message["reactions"] = [],
): Message => ({
  id: "one",
  channel_id: "chat",
  revision,
  content,
  reactions,
  author: { id: "author", name: "Bob", avatar_url: null },
  created_at: "2026-10-05T00:00:00Z",
  edited_at: null,
  mentions: [],
  mention_everyone: false,
  attachments: [],
});
const json = (body: unknown) =>
  new Response(JSON.stringify(body), {
    headers: { "Content-Type": "application/json" },
  });
let client: QueryClient;
let authUser = user;
let respond: (method: string) => Response | Promise<Response>;
function options() {
  const s = takeStamp()!;
  return {
    ...messageQueryOptions(client, s.userId, s.generation, "chat"),
    staleTime: 0,
  };
}
function cached() {
  return client
    .getQueryData<InfiniteData<MessagePage>>(options().queryKey)
    ?.pages.flatMap((p) => p.messages);
}
function event(type: "e" | "d", revision: number, message?: Message) {
  const s = takeStamp()!;
  applyChannelEvent(client, s.userId, s.generation, {
    t: type,
    c: "chat",
    i: "one",
    r: revision,
    d: message,
  });
}
function held() {
  let resolve!: (r: Response) => void;
  const promise = new Promise<Response>((r) => {
    resolve = r;
  });
  return { resolve, promise };
}
beforeEach(async () => {
  resetSessionForTests();
  authUser = user;
  client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  respond = () => json({ messages: [row(1)], has_more: false });
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL, init: RequestInit = {}) =>
      Promise.resolve(
        String(input).includes("/auth/login")
          ? json({ user: authUser, csrf_token: "csrf" })
          : respond(init.method ?? "GET"),
      ),
    ),
  );
  await login(user.email, "password");
  await client.fetchInfiniteQuery(options());
});
afterEach(() => {
  client.clear();
  resetSessionForTests();
  vi.unstubAllGlobals();
});

describe("separate reaction intent overlay", () => {
  it("changes only own vote, retains concurrent foreign votes, and never mutates canonical data", () => {
    const canonical = [
      { emoji: "❤️", user_ids: ["other"] },
      { emoji: "👍", user_ids: ["me", "other"] },
    ];
    const original = structuredClone(canonical);
    const s = takeStamp()!;
    expect(
      displayedReactions(canonical, "me", [
        { emoji: "❤️", add: true, scope: s },
      ]),
    ).toEqual([
      { emoji: "❤️", user_ids: ["other", "me"] },
      { emoji: "👍", user_ids: ["me", "other"] },
    ]);
    expect(
      displayedReactions(canonical, "me", [
        {
          emoji: "👍",
          add: false,
          scope: s,
        },
      ]),
    ).toEqual([
      { emoji: "❤️", user_ids: ["other"] },
      { emoji: "👍", user_ids: ["other"] },
    ]);
    expect(canonical).toEqual(original);
    expect(
      displayedReactions(canonical, "new-account", [
        {
          emoji: "❤️",
          add: true,
          scope: s,
        },
      ]),
    ).toEqual(canonical);
  });
  it("shows several votes on their way at once, the last on an emoji (GEL-100)", () => {
    const scope = takeStamp()!;
    expect(
      displayedReactions([{ emoji: "👍", user_ids: ["other"] }], "me", [
        { emoji: "👍", add: true, scope },
        { emoji: "🎉", add: true, scope },
        { emoji: "👍", add: false, scope },
      ]),
    ).toEqual([
      { emoji: "👍", user_ids: ["other"] },
      { emoji: "🎉", user_ids: ["me"] },
    ]);
  });
  it("a moderator's removal hides another user's vote or the whole emoji at once (GEL-149)", () => {
    const canonical = [
      { emoji: "❤️", user_ids: ["other", "third"] },
      { emoji: "👍", user_ids: ["other"] },
    ];
    const s = takeStamp()!;
    expect(
      displayedReactions(canonical, "me", undefined, {
        emoji: "❤️",
        of: "other",
        scope: s,
      }),
    ).toEqual([
      { emoji: "❤️", user_ids: ["third"] },
      { emoji: "👍", user_ids: ["other"] },
    ]);
    expect(
      displayedReactions(canonical, "me", undefined, {
        emoji: "❤️",
        of: null,
        scope: s,
      }),
    ).toEqual([{ emoji: "👍", user_ids: ["other"] }]);
    expect(
      displayedReactions(canonical, "new-account", undefined, {
        emoji: "❤️",
        of: null,
        scope: s,
      }),
    ).toEqual(canonical);
  });
  it("a moderator's removal asks for one user's reaction or all of the emoji, and applies the answer", async () => {
    const paths: string[] = [];
    const answer = row(3, "text", [{ emoji: "👍", user_ids: ["other"] }]);
    vi.stubGlobal(
      "fetch",
      vi.fn((input: RequestInfo | URL, init: RequestInit = {}) => {
        paths.push(`${init.method} ${String(input)}`);
        return Promise.resolve(json(answer));
      }),
    );
    const observer = new MutationObserver(
      client,
      removalMutationOptions(client, "chat", "one"),
    );
    await observer.mutate({ emoji: "❤️", of: "other", scope: takeStamp()! });
    await observer.mutate({ emoji: "❤️", of: null, scope: takeStamp()! });
    expect(paths).toEqual([
      "DELETE /api/messages/one/reactions/%E2%9D%A4%EF%B8%8F/users/other",
      "DELETE /api/messages/one/reactions/%E2%9D%A4%EF%B8%8F/all",
    ]);
    expect(cached()?.[0]).toEqual(answer);
  });
  it("a failed click cannot roll back an intervening edit or another user's reaction", async () => {
    const late = held();
    respond = (method) =>
      method === "PUT"
        ? late.promise
        : json({
            messages: [
              row(5, "new text", [{ emoji: "👍", user_ids: ["other"] }]),
            ],
            has_more: false,
          });
    const observer = new MutationObserver(
      client,
      reactionMutationOptions(client, "chat", "one"),
    );
    const pending = observer
      .mutate({ emoji: "❤️", add: true, scope: takeStamp()! })
      .catch(() => undefined);
    await vi.waitFor(() =>
      expect(observer.getCurrentResult().isPending).toBe(true),
    );
    event("e", 5, row(5, "new text", [{ emoji: "👍", user_ids: ["other"] }]));
    late.resolve(
      new Response(JSON.stringify({ error: "forbidden" }), {
        status: 403,
        headers: { "Content-Type": "application/json" },
      }),
    );
    await pending;
    expect(cached()?.[0]).toEqual(
      row(5, "new text", [{ emoji: "👍", user_ids: ["other"] }]),
    );
  });
  it("a delayed lower revision reply loses to edit and does not resurrect a delete", async () => {
    const late = held();
    respond = () => late.promise;
    const observer = new MutationObserver(
      client,
      reactionMutationOptions(client, "chat", "one"),
    );
    const pending = observer.mutate({
      emoji: "❤️",
      add: true,
      scope: takeStamp()!,
    });
    await vi.waitFor(() =>
      expect(observer.getCurrentResult().isPending).toBe(true),
    );
    event(
      "e",
      8,
      row(8, "later edit", [{ emoji: "❤️", user_ids: ["me", "other"] }]),
    );
    event("d", 9);
    late.resolve(json(row(7, "old text", [{ emoji: "❤️", user_ids: ["me"] }])));
    await pending;
    expect(cached()).toEqual([]);
  });
  it("leaves out a frame with `reactions: {}`", () => {
    vi.spyOn(console, "warn").mockImplementation(() => {});
    const before = cached()?.[0];
    event("e", 15, {
      ...row(15, "changed by a broken frame"),
      reactions: {} as Message["reactions"],
    });
    expect(cached()?.[0]).toEqual(before);
    expect(cached()?.[0]?.content).not.toBe("changed by a broken frame");
  });
  it("a 21st different reaction says the limit of 20 (GEL-539)", async () => {
    respond = (method) =>
      method === "PUT"
        ? new Response(
            JSON.stringify({
              error: "validation_failed",
              fields: { emoji: "limit" },
            }),
            { status: 422, headers: { "Content-Type": "application/json" } },
          )
        : json({ messages: [row(1)], has_more: false });
    const react = () =>
      new MutationObserver(
        client,
        reactionMutationOptions(client, "chat", "one"),
      )
        .mutate({ emoji: "🦆", add: true, scope: takeStamp()! })
        .catch(() => undefined);
    try {
      await react();
      setLocale("en", { persist: false });
      await react();
      expect(useToasts.getState().toasts.map((toast) => toast.message)).toEqual(
        [
          "Reaktion nicht gespeichert. Eine Nachricht kann höchstens 20 verschiedene Reaktionen haben.",
          "Reaction not saved. A message can have at most 20 different reactions.",
        ],
      );
    } finally {
      setLocale("de", { persist: false });
      clearToasts();
    }
  });
  it("the next authoritative read carries reactions after reconnect", async () => {
    respond = () =>
      json({
        messages: [row(15, "text", [{ emoji: "👩‍💻", user_ids: ["other"] }])],
        has_more: false,
      });
    await client.fetchInfiniteQuery(options());
    event("e", 14, row(14));
    expect(cached()?.[0]?.reactions).toEqual([
      { emoji: "👩‍💻", user_ids: ["other"] },
    ]);
  });
  it("old account replies cannot write into a new account cache", async () => {
    const late = held();
    respond = () => late.promise;
    const old = takeStamp()!;
    const observer = new MutationObserver(
      client,
      reactionMutationOptions(client, "chat", "one"),
    );
    const pending = observer
      .mutate({ emoji: "❤️", add: true, scope: old })
      .catch(() => undefined);
    await vi.waitFor(() =>
      expect(observer.getCurrentResult().isPending).toBe(true),
    );
    const oldKey = messageQueryOptions(
      client,
      old.userId,
      old.generation,
      "chat",
    ).queryKey;
    authUser = { ...user, id: "new-user", email: "other@test.invalid" };
    await login(authUser.email, "password");
    client.setQueryData(options().queryKey, {
      pages: [{ messages: [row(1, "new user text")], has_more: false }],
      pageParams: [null],
    });
    late.resolve(
      json(row(20, "wrong account", [{ emoji: "❤️", user_ids: ["me"] }])),
    );
    await pending;
    expect(
      client.getQueryData<InfiniteData<MessagePage>>(oldKey)?.pages[0]
        ?.messages[0]?.revision,
    ).toBe(1);
    expect(cached()?.[0]?.content).toBe("new user text");
  });
  it("rejects temporary and stale identities before making HTTP requests", async () => {
    const s = takeStamp()!;
    const fetch = vi.mocked(globalThis.fetch);
    fetch.mockClear();
    await expect(
      reactionMutationOptions(client, "chat", "tmp:pending").mutationFn({
        emoji: "😀",
        add: true,
        scope: s,
      }),
    ).rejects.toHaveProperty("name", "AbortError");
    await expect(
      reactionMutationOptions(client, "chat", "one").mutationFn({
        emoji: "😀",
        add: true,
        scope: { ...s, generation: s.generation + 1 },
      }),
    ).rejects.toHaveProperty("name", "AbortError");
    expect(fetch).not.toHaveBeenCalled();
  });
});

describe("reactors of one emoji", () => {
  it("are everyone who reacted, former members without a name (GEL-100)", () => {
    const lena = { id: "l", name: "Lena", avatar_url: "/lena.png" };
    const tom = { id: "t", name: "Tom" };
    expect(reactorsOf(["t", "gone", "l", "gone-too"], [lena, tom])).toEqual([
      { id: "t", member: tom },
      { id: "gone", member: undefined },
      { id: "l", member: lena },
      { id: "gone-too", member: undefined },
    ]);
  });
});

describe("reactor names", () => {
  const names: Record<string, string> = { r: "Rafi", l: "Lena", m: "Mia" };
  const nameOf = (id: string) => names[id];

  it("lists up to three people and counts the rest", () => {
    expect(reactorNames(["r"], nameOf, "me")).toBe("Rafi");
    expect(reactorNames(["r", "m"], nameOf, "me")).toBe("Rafi und Mia");
    expect(reactorNames(["r", "l", "m"], nameOf, "me")).toBe(
      "Rafi, Lena und Mia",
    );
    expect(reactorNames(["r", "l", "m", "x", "y"], nameOf, "me")).toBe(
      "Rafi, Lena, Mia und 2 weitere",
    );
  });

  it("names the viewer as du and counts people no longer listed", () => {
    expect(reactorNames(["me", "r"], nameOf, "me")).toBe("du und Rafi");
    expect(reactorNames(["r", "gone"], nameOf, "me")).toBe(
      "Rafi und 1 weitere",
    );
  });

  it("lists them in English after a switch", () => {
    setLocale("en", { persist: false });
    try {
      expect(reactorNames(["me", "r", "l"], nameOf, "me")).toBe(
        "you, Rafi and Lena",
      );
      expect(reactorNames(["r", "l", "m", "x"], nameOf, "me")).toBe(
        "Rafi, Lena, Mia and 1 more",
      );
    } finally {
      setLocale("de", { persist: false });
    }
  });
});
