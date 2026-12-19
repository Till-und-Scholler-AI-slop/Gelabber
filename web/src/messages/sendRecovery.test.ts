import {
  MutationObserver,
  QueryClient,
  onlineManager,
  type InfiniteData,
} from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { login, resetSessionForTests } from "../auth/session.ts";
import { takeStamp } from "../auth/scope.ts";
import { releaseUserScope } from "../auth/release.ts";
import { errorMessage } from "../auth/rules.ts";
import { clearToasts, useToasts } from "../components/toasts.ts";
import {
  resetPendingMessages,
  usePendingMessages,
  discardAttempt,
  displayPending,
} from "./pending.ts";
import { visibleMessages } from "./pages.ts";
import {
  applyChannelEvent,
  deleteMessageOptions,
  editMessageOptions,
  messageKeys,
  FLUSH_RETRY_MS,
  messageQueryOptions,
  sendMessageAttempt,
  sendMessageOptions,
  watchOutbox,
} from "./queries.ts";
import { replyTo, type Message, type MessagePage } from "./types.ts";

const user = {
  id: "a",
  name: "Ada",
  username: "ada",
  username_chosen: true,
  email: "a@example.test",
  locale: "de",
  avatar_url: null,
  created_at: "2026-09-28T00:00:00Z",
};
const author = { id: user.id, name: user.name, avatar_url: null };
const row = (id: string, content = id): Message => ({
  id,
  content,
  channel_id: "c",
  author,
  reactions: [],
  mentions: [],
  mention_everyone: false,
  revision: 1,
  attachments: [],
  created_at: "2026-09-28T00:00:00Z",
  edited_at: null,
});
const json = (status: number, body: unknown) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
function held() {
  let resolve!: (r: Response) => void;
  const promise = new Promise<Response>((r) => {
    resolve = r;
  });
  return { promise, resolve };
}
let requests: string[];
function routes(
  handler: (key: string, init: RequestInit) => Response | Promise<Response>,
) {
  vi.stubGlobal(
    "fetch",
    vi.fn((url: RequestInfo | URL, init: RequestInit = {}) => {
      const key = `${init.method ?? "GET"} ${String(url)}`;
      requests.push(key);
      return Promise.resolve(
        key === "POST /api/auth/login"
          ? json(200, { user, csrf_token: "csrf" })
          : handler(key, init),
      );
    }),
  );
}
const attempts = () => Object.values(usePendingMessages.getState().attempts);
beforeEach(() => {
  resetSessionForTests();
  resetPendingMessages();
  clearToasts();
  requests = [];
});
afterEach(() => {
  resetSessionForTests();
  resetPendingMessages();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("durable send attempts with controlled HTTP responses", () => {
  it("retains late failed A while parallel B succeeds without any observer", async () => {
    const a = held();
    routes((_key, init) =>
      JSON.parse(String(init.body)).content === "A"
        ? a.promise
        : json(200, row("server-b", "B")),
    );
    await login(user.email, "password");
    const first = sendMessageAttempt("c", author, { content: "A" }).catch(
      (error: unknown) => error,
    );
    await sendMessageAttempt("c", author, { content: "B" });
    a.resolve(json(429, { error: "rate_limited" }));
    await first;
    expect(attempts()).toMatchObject([
      { content: "A", status: "failed", stage: "bind" },
    ]);
    // The failed row reports it; a toast would say the same twice.
    expect(useToasts.getState().toasts).toEqual([]);
    // Off screen the confirmed B is released; the failed A row stays.
    expect(
      usePendingMessages.getState().byChannel.c?.map((m) => m.content),
    ).toEqual(["A"]);
    // Navigation does not own or remove the store; an exact retry reuses A's id.
    const failed = attempts()[0]!;
    routes(() => json(200, row("server-a", "A")));
    await sendMessageAttempt("c", author, {
      content: "ignored",
      attemptId: failed.id,
    });
    expect(attempts()).toEqual([]);
    expect(usePendingMessages.getState().byChannel.c).toEqual([]);
    expect(requests.filter((k) => k.includes("/messages"))).toHaveLength(3);
  });
  it("retries only bind after PUT succeeded, keeps the file and blocks double retry", async () => {
    const bind = held();
    let writes = 0;
    routes((key) => {
      if (key.endsWith("/attachments"))
        return json(200, {
          id: "attachment",
          upload_url: "https://objects.test/put",
          headers: {},
        });
      if (key.startsWith("PUT")) return new Response(null, { status: 200 });
      return ++writes === 1
        ? json(429, { error: "rate_limited" })
        : bind.promise;
    });
    await login(user.email, "password");
    const file = new File([new Uint8Array([1, 2, 3])], "test.png", {
      type: "image/png",
    });
    await sendMessageAttempt("c", author, {
      content: "image",
      files: [file],
    }).catch(() => undefined);
    const failed = attempts()[0]!;
    expect(failed).toMatchObject({
      files: [file],
      uploadedIds: ["attachment"],
      stage: "bind",
      status: "failed",
    });
    const retry = sendMessageAttempt("c", author, {
      content: "",
      attemptId: failed.id,
    });
    await expect(
      sendMessageAttempt("c", author, { content: "", attemptId: failed.id }),
    ).rejects.toThrow("läuft bereits");
    bind.resolve(
      json(200, {
        ...row("server"),
        attachments: [
          {
            id: "attachment",
            filename: "test.png",
            content_type: "image/png",
            size: 3,
          },
        ],
      }),
    );
    await retry;
    expect(requests.filter((k) => k.endsWith("/attachments"))).toHaveLength(1);
    expect(requests.filter((k) => k.startsWith("PUT"))).toHaveLength(1);
    expect(writes).toBe(2);
  });
  it("binds the uploads of a draft taken back from a failed send", async () => {
    let presigns = 0;
    let writes = 0;
    routes((key) => {
      if (key.endsWith("/attachments"))
        return json(200, {
          id: `attachment-${++presigns}`,
          upload_url: "https://objects.test/put",
          headers: {},
        });
      if (key.startsWith("PUT")) return new Response(null, { status: 200 });
      return ++writes === 1
        ? json(429, { error: "rate_limited" })
        : json(200, row("server"));
    });
    await login(user.email, "password");
    const files = [new File(["a"], "a.png", { type: "image/png" })];
    await sendMessageAttempt("c", author, { content: "", files }).catch(
      () => undefined,
    );
    discardAttempt(attempts()[0]!.id);
    // "Entwurf übernehmen" keeps the same File objects.
    await sendMessageAttempt("c", author, { content: "neu", files });
    expect(presigns).toBe(1);
    expect(requests.filter((k) => k.startsWith("PUT"))).toHaveLength(1);
    // Bound now: attaching the same file again uploads it again.
    await sendMessageAttempt("c", author, { content: "nochmal", files });
    expect(presigns).toBe(2);
  });

  it("shows the server's reason when a GIF send is refused (#581)", async () => {
    routes(() =>
      json(422, { error: "validation_failed", fields: { gif: "invalid" } }),
    );
    await login(user.email, "password");
    const gif = {
      slug: "hello-hi-662--kgmD1VZja",
      query: "hello",
      gif: {
        provider: "klipy",
        slug: "hello-hi-662--kgmD1VZja",
        title: "Hello",
        url: "https://static.klipy.com/a.webp",
        still: null,
        width: 220,
        height: 220,
      },
    };
    await sendMessageAttempt("c", author, { content: "", gif }).catch(
      () => undefined,
    );
    const failed = attempts()[0]!;
    expect(failed.status).toBe("failed");
    expect(failed.error).toBe("Dieses GIF ist nicht mehr verfügbar.");
  });

  // The API asks the GIF service before it saves anything, so its own
  // answer about that service leaves no doubt (GEL-216).
  it.each([
    [502, "upstream_unavailable"],
    [503, "upstream_quota"],
  ] as const)(
    "offers a GIF again after %s %s, which saved nothing",
    async (status, code) => {
      routes(() => json(status, { error: code }));
      await login(user.email, "password");
      const gif = {
        slug: "hello-hi-662--kgmD1VZja",
        query: "hello",
        gif: {
          provider: "klipy",
          slug: "hello-hi-662--kgmD1VZja",
          title: "Hello",
          url: "https://static.klipy.com/a.webp",
          still: null,
          width: 220,
          height: 220,
        },
      };
      await sendMessageAttempt("c", author, { content: "", gif }).catch(
        () => undefined,
      );
      expect(attempts()).toMatchObject([
        { status: "failed", error: errorMessage(code), retry: true },
      ]);
    },
  );

  it("leaves no failed row when the user blocks the peer (#619)", async () => {
    routes(() => json(403, { error: "blocked" }));
    await login(user.email, "password");
    await expect(
      sendMessageAttempt("c", author, { content: "Hallo" }),
    ).rejects.toThrow();
    expect(attempts()).toEqual([]);
    expect(usePendingMessages.getState().byChannel.c ?? []).toEqual([]);
    expect(useToasts.getState().toasts).toEqual([]);
  });

  it("uploads only the turned-down file again, naming it", async () => {
    let presigns = 0;
    let writes = 0;
    routes((key) => {
      if (key.endsWith("/attachments"))
        return json(200, {
          id: `attachment-${++presigns}`,
          upload_url: "https://objects.test/put",
          headers: {},
        });
      if (key.startsWith("PUT")) return new Response(null, { status: 200 });
      return ++writes === 1
        ? json(422, {
            error: "validation_failed",
            fields: { "attachment_ids.1": "mismatch" },
          })
        : json(200, row("server"));
    });
    await login(user.email, "password");
    const files = [
      new File(["a"], "a.png", { type: "image/png" }),
      new File(["b"], "liste.csv", { type: "text/csv" }),
    ];
    await sendMessageAttempt("c", author, { content: "", files }).catch(
      () => undefined,
    );
    const failed = attempts()[0]!;
    expect(failed.status).toBe("failed");
    expect(failed.uploadedIds).toEqual([]);
    expect(failed.error).toContain("liste.csv: ");
    await sendMessageAttempt("c", author, {
      content: "",
      attemptId: failed.id,
    });
    // Only the rejected file goes up again; a.png binds as it arrived.
    expect(presigns).toBe(3);
    expect(requests.filter((k) => k.startsWith("PUT"))).toHaveLength(3);
  });
  // GEL-216: the stored attempt says whether "Erneut senden" can help.
  it.each([
    [
      "a file whose content the server refused",
      { "attachment_ids.0": "mismatch" },
      false,
    ],
    ["uploads that expired", { attachment_ids: "invalid" }, true],
    ["uploads of the wrong size", { size: "invalid" }, true],
  ] as const)(
    "offers the retry after %s only where it helps",
    async (_name, fields, retry) => {
      routes((key) => {
        if (key.endsWith("/attachments"))
          return json(200, {
            id: "attachment",
            upload_url: "https://objects.test/put",
            headers: {},
          });
        if (key.startsWith("PUT")) return new Response(null, { status: 200 });
        return json(422, { error: "validation_failed", fields });
      });
      await login(user.email, "password");
      await sendMessageAttempt("c", author, {
        content: "",
        files: [new File(["a"], "a.png", { type: "image/png" })],
      }).catch(() => undefined);
      expect(attempts()).toMatchObject([
        { status: "failed", stage: "bind", uploadedIds: [], retry },
      ]);
    },
  );

  it("offers no retry for a file the server finds too large", async () => {
    routes((key) =>
      key.endsWith("/attachments")
        ? json(422, {
            error: "validation_failed",
            fields: { size: "too_long" },
          })
        : json(200, row("server")),
    );
    await login(user.email, "password");
    await sendMessageAttempt("c", author, {
      content: "",
      files: [new File(["a"], "a.png", { type: "image/png" })],
    }).catch(() => undefined);
    expect(attempts()).toMatchObject([
      {
        status: "failed",
        stage: "presign",
        // The answer names no limit, so the text invents none (GEL-614).
        error: "Die Datei ist größer, als dieser Server erlaubt.",
        retry: false,
      },
    ]);
  });

  // The bind may have been saved: the retry's nonce lets the server answer
  // with that message instead of saving it twice.
  it("retries a bind the server failed with the same nonce", async () => {
    const nonces: string[] = [];
    routes((key, init) => {
      if (!key.endsWith("/messages")) return json(200, null);
      nonces.push(JSON.parse(String(init.body)).nonce as string);
      return nonces.length === 1
        ? json(500, { error: "internal" })
        : json(200, row("server-1", "maybe"));
    });
    await login(user.email, "password");
    await sendMessageAttempt("c", author, { content: "maybe" }).catch(
      () => undefined,
    );
    const failed = attempts()[0]!;
    expect(failed).toMatchObject({
      status: "failed",
      error: "Nachricht speichern fehlgeschlagen.",
      retry: true,
    });
    await sendMessageAttempt("c", author, {
      content: "",
      attemptId: failed.id,
    });
    expect(nonces).toHaveLength(2);
    expect(nonces[1]).toBe(nonces[0]);
    expect(attempts()).toEqual([]);
  });

  it("asks the server to mention the answered author or not, also on a retry (GEL-228)", async () => {
    const bodies: Record<string, unknown>[] = [];
    routes((key, init) => {
      if (!key.endsWith("/messages")) return json(200, null);
      bodies.push(JSON.parse(String(init.body)) as Record<string, unknown>);
      return bodies.length === 1
        ? json(500, { error: "internal" })
        : json(200, row("server-r", "leise"));
    });
    await login(user.email, "password");
    const original = replyTo(row("o", "frage"));
    await sendMessageAttempt("c", author, {
      content: "leise",
      replyTo: { original, notify: false },
    }).catch(() => undefined);
    await sendMessageAttempt("c", author, {
      content: "",
      attemptId: attempts()[0]!.id,
    });
    expect(bodies).toHaveLength(2);
    for (const body of bodies)
      expect(body).toMatchObject({ reply_to: "o", reply_mention: false });
    await sendMessageAttempt("c", author, {
      content: "laut",
      replyTo: { original, notify: true },
    });
    expect(bodies[2]).toMatchObject({ reply_to: "o", reply_mention: true });
    await sendMessageAttempt("c", author, { content: "ohne" });
    expect(bodies[3]).not.toHaveProperty("reply_mention");
  });

  it.each(["presign", "upload"])(
    "stops after account release during held %s",
    async (stage) => {
      const response = held();
      routes((key) =>
        key.endsWith("/attachments")
          ? stage === "presign"
            ? response.promise
            : json(200, {
                id: "file",
                upload_url: "https://objects.test/put",
                headers: {},
              })
          : response.promise,
      );
      await login(user.email, "password");
      const done = sendMessageAttempt("c", author, {
        content: "file",
        files: [new File(["a"], "a.png", { type: "image/png" })],
      }).catch((error: unknown) => error);
      await vi.waitFor(() => expect(attempts()[0]?.stage).toBe(stage));
      const controller = attempts()[0]!.controller;
      releaseUserScope(null);
      expect(controller.signal.aborted).toBe(true);
      response.resolve(
        stage === "presign"
          ? json(200, {
              id: "file",
              upload_url: "https://objects.test/put",
              headers: {},
            })
          : new Response(null, { status: 200 }),
      );
      expect(await done).toMatchObject({ name: "AbortError" });
      expect(requests.some((k) => k.endsWith("/messages"))).toBe(false);
      expect(attempts()).toEqual([]);
    },
  );
  it("shows a send made offline at once and sends it once the device is back", async () => {
    routes(() => json(200, row("server-o", "offline")));
    await login(user.email, "password");
    const stop = watchOutbox({
      status: "connecting",
      onStatus: () => () => {},
    });
    onlineManager.setOnline(false);
    try {
      const sending = sendMessageAttempt("c", author, { content: "offline" });
      await new Promise((resolve) => setTimeout(resolve, 0));
      // GEL-306: it waits for the connection, said so on its row.
      expect(attempts()).toMatchObject([
        { content: "offline", status: "queued" },
      ]);
      expect(
        usePendingMessages.getState().byChannel.c?.map((m) => m.content),
      ).toEqual(["offline"]);
      expect(requests.filter((k) => k.includes("/messages"))).toEqual([]);
      onlineManager.setOnline(true);
      await sending;
      expect(attempts()).toEqual([]);
      expect(requests.filter((k) => k.endsWith("/messages"))).toHaveLength(1);
    } finally {
      stop();
      onlineManager.setOnline(true);
    }
  });

  it("tries a send anyway when the device keeps saying offline", async () => {
    routes(() => json(200, row("server-w", "waited")));
    await login(user.email, "password");
    onlineManager.setOnline(false);
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    try {
      const sending = sendMessageAttempt("c", author, { content: "waited" });
      await vi.advanceTimersByTimeAsync(FLUSH_RETRY_MS.first - 1);
      expect(attempts()).toMatchObject([
        { content: "waited", status: "queued" },
      ]);
      expect(requests.filter((k) => k.endsWith("/messages"))).toEqual([]);
      await vi.advanceTimersByTimeAsync(1);
      await sending;
      expect(attempts()).toEqual([]);
      expect(requests.filter((k) => k.endsWith("/messages"))).toHaveLength(1);
    } finally {
      vi.useRealTimers();
      onlineManager.setOnline(true);
    }
  });
});

describe("per-row rollback using real mutation observers", () => {
  let client: QueryClient;
  beforeEach(async () => {
    routes(() => json(200, null));
    await login(user.email, "password");
    client = new QueryClient({
      defaultOptions: { mutations: { retry: false } },
    });
  });
  afterEach(() => client.clear());
  function key() {
    const stamp = takeStamp()!;
    return messageKeys.channel(stamp.userId, stamp.generation, "c");
  }
  function cached() {
    return client
      .getQueryData<InfiniteData<MessagePage>>(key())!
      .pages.flatMap((p) => p.messages);
  }
  function seed() {
    client.setQueryData(key(), {
      pages: [
        {
          messages: [row("one"), row("two")],
          has_more: true,
          older: "boundary",
        },
      ],
      pageParams: [undefined],
    });
  }
  function event(id: string, t: "e" | "d" = "e") {
    const stamp = takeStamp()!;
    applyChannelEvent(client, stamp.userId, stamp.generation, {
      t,
      c: "c",
      i: id,
      d: { ...row(id, "new event"), edited_at: "2099-01-01T00:00:00Z" },
    });
  }
  it("late edit failure rolls back one row and preserves another row's event", async () => {
    seed();
    const response = held();
    routes(() => response.promise);
    const mutation = new MutationObserver(
      client,
      editMessageOptions(client, "c"),
    );
    const done = mutation
      .mutate({ id: "one", content: "optimistic" })
      .catch(() => undefined);
    await vi.waitFor(() => expect(cached()[0]?.content).toBe("optimistic"));
    event("two");
    response.resolve(json(503, { error: "unavailable" }));
    await done;
    expect(cached().map((r) => r.content)).toEqual(["one", "new event"]);
  });
  it("an edit takes its removed attachments off at once and a failure puts them back", async () => {
    const files = ["keep", "drop"].map((id) => ({
      id,
      filename: `${id}.txt`,
      content_type: "text/plain",
      size: 1,
      url: `/${id}`,
    }));
    seed();
    client.setQueryData<InfiniteData<MessagePage>>(
      key(),
      (cache) =>
        cache && {
          ...cache,
          pages: cache.pages.map((page) => ({
            ...page,
            messages: page.messages.map((message) =>
              message.id === "one"
                ? { ...message, attachments: files }
                : message,
            ),
          })),
        },
    );
    const shown = () => cached()[0]?.attachments.map((file) => file.id);
    const response = held();
    routes(() => response.promise);
    const done = new MutationObserver(client, editMessageOptions(client, "c"))
      .mutate({
        id: "one",
        content: "one",
        files: { removed: ["drop"], spoilers: {} },
      })
      .catch(() => undefined);
    await vi.waitFor(() => expect(shown()).toEqual(["keep"]));
    response.resolve(json(503, { error: "unavailable" }));
    await done;
    expect(shown()).toEqual(["keep", "drop"]);
  });
  it("a spoiler mark alone does not make the message an edited one", async () => {
    seed();
    const pic = {
      id: "a",
      filename: "a.png",
      content_type: "image/png",
      size: 1,
    };
    client.setQueryData<InfiniteData<MessagePage>>(
      key(),
      (cache) =>
        cache && {
          ...cache,
          pages: cache.pages.map((page) => ({
            ...page,
            messages: page.messages.map((message) => ({
              ...message,
              attachments: [pic],
            })),
          })),
        },
    );
    const response = held();
    routes(() => response.promise);
    const done = new MutationObserver(client, editMessageOptions(client, "c"))
      .mutate({
        id: "one",
        content: "one",
        files: { removed: [], spoilers: { a: true } },
      })
      .catch(() => undefined);
    await vi.waitFor(() =>
      expect(cached()[0]?.attachments[0]?.spoiler).toBe(true),
    );
    expect(cached()[0]?.edited_at).toBeNull();
    response.resolve(json(503, { error: "unavailable" }));
    await done;
    expect(cached()[0]?.attachments[0]?.spoiler).toBeUndefined();
  });
  it("does not undo a newer event on the same edited row", async () => {
    seed();
    const response = held();
    routes(() => response.promise);
    const mutation = new MutationObserver(
      client,
      editMessageOptions(client, "c"),
    );
    const done = mutation
      .mutate({ id: "one", content: "optimistic" })
      .catch(() => undefined);
    await vi.waitFor(() => expect(cached()[0]?.content).toBe("optimistic"));
    event("one");
    response.resolve(json(503, { error: "unavailable" }));
    await done;
    expect(cached()[0]?.content).toBe("new event");
  });
  it("late delete failure restores only its row and keeps the page boundary", async () => {
    seed();
    const response = held();
    routes(() => response.promise);
    const mutation = new MutationObserver(
      client,
      deleteMessageOptions(client, "c"),
    );
    const done = mutation.mutate("one").catch(() => undefined);
    await vi.waitFor(() => expect(cached()).toHaveLength(1));
    event("two");
    response.resolve(json(503, { error: "unavailable" }));
    await done;
    expect(cached().map((r) => r.content)).toEqual(["one", "new event"]);
    expect(
      client.getQueryData<InfiniteData<MessagePage>>(key())?.pages[0]?.older,
    ).toBe("boundary");
  });
  it("does not resurrect a newer authoritative delete", async () => {
    seed();
    const response = held();
    routes(() => response.promise);
    const mutation = new MutationObserver(
      client,
      deleteMessageOptions(client, "c"),
    );
    const done = mutation.mutate("one").catch(() => undefined);
    await vi.waitFor(() => expect(cached()).toHaveLength(1));
    event("one", "d");
    response.resolve(json(503, { error: "unavailable" }));
    await done;
    expect(cached().map((r) => r.id)).toEqual(["two"]);
  });
  it("reviewer successful PATCH must replace an older REST snapshot", async () => {
    seed();
    const response = held();
    routes((key) =>
      key.startsWith("GET ")
        ? json(200, {
            messages: [row("one", "one"), row("two")],
            has_more: false,
          })
        : response.promise,
    );
    const mutation = new MutationObserver(
      client,
      editMessageOptions(client, "c"),
    );
    const done = mutation.mutate({ id: "one", content: "earlier edit" });
    await vi.waitFor(() => expect(cached()[0]?.content).toBe("earlier edit"));
    const stamp = takeStamp()!;
    await client.invalidateQueries({
      queryKey: key(),
      exact: true,
      refetchType: "none",
    });
    await client.fetchInfiniteQuery(
      messageQueryOptions(client, stamp.userId, stamp.generation, "c"),
    );
    expect(cached()[0]?.content).toBe("one");
    response.resolve(
      json(200, {
        ...row("one", "earlier edit"),
        edited_at: "2026-09-28T00:00:01Z",
      }),
    );
    await done;
    expect(cached()[0]?.content).toBe("earlier edit");
  });
  it("settles its own optimistic clock with the canonical server edit", async () => {
    seed();
    const response = held();
    routes(() => response.promise);
    const mutation = new MutationObserver(
      client,
      editMessageOptions(client, "c"),
    );
    const done = mutation.mutate({ id: "one", content: "own edit" });
    await vi.waitFor(() => expect(cached()[0]?.content).toBe("own edit"));
    const canonical = {
      ...row("one", "canonical edit"),
      edited_at: "2026-09-28T00:00:01Z",
    };
    response.resolve(json(200, canonical));
    await done;
    expect(cached()[0]).toEqual(canonical);
  });
  it("reviewer late PATCH response cannot replace a newer REST row", async () => {
    seed();
    const response = held();
    routes((key) =>
      key.startsWith("GET ")
        ? json(200, {
            messages: [
              {
                ...row("one", "newer REST"),
                edited_at: "2099-01-01T00:00:00Z",
              },
              row("two"),
            ],
            has_more: false,
          })
        : response.promise,
    );
    const mutation = new MutationObserver(
      client,
      editMessageOptions(client, "c"),
    );
    const done = mutation.mutate({ id: "one", content: "earlier edit" });
    await vi.waitFor(() => expect(cached()[0]?.content).toBe("earlier edit"));
    const stamp = takeStamp()!;
    await client.invalidateQueries({
      queryKey: key(),
      exact: true,
      refetchType: "none",
    });
    await client.fetchInfiniteQuery(
      messageQueryOptions(client, stamp.userId, stamp.generation, "c"),
    );
    expect(cached()[0]?.content).toBe("newer REST");
    response.resolve(
      json(200, {
        ...row("one", "earlier edit"),
        edited_at: "2026-09-28T00:00:01Z",
      }),
    );
    await done;
    expect(cached()[0]?.content).toBe("newer REST");
  });
});

describe("own live event before the POST answer (#355)", () => {
  let client: QueryClient;
  beforeEach(() => {
    client = new QueryClient();
  });
  afterEach(() => client.clear());
  function seed() {
    const stamp = takeStamp()!;
    client.setQueryData(
      messageKeys.channel(stamp.userId, stamp.generation, "c"),
      {
        pages: [{ messages: [row("old")], has_more: false }],
        pageParams: [undefined],
      },
    );
  }
  function shown() {
    const stamp = takeStamp()!;
    const data = client.getQueryData<InfiniteData<MessagePage>>(
      messageKeys.channel(stamp.userId, stamp.generation, "c"),
    )!;
    return visibleMessages(
      data.pages,
      usePendingMessages.getState().byChannel.c ?? [],
    ).map((m) => m.id);
  }
  function echo(nonce: string, id = "server-1") {
    const stamp = takeStamp()!;
    applyChannelEvent(client, stamp.userId, stamp.generation, {
      t: "c",
      c: "c",
      i: id,
      d: { ...row(id, "hallo"), nonce },
    });
  }
  async function posted(): Promise<string> {
    await vi.waitFor(() =>
      expect(requests).toContain("POST /api/channels/c/messages"),
    );
    const body = (vi.mocked(fetch).mock.calls.at(-1)![1] as RequestInit).body;
    return JSON.parse(String(body)).nonce as string;
  }

  it("swaps the pending row for the event's row at once", async () => {
    const answer = held();
    routes(() => answer.promise);
    await login(user.email, "password");
    seed();
    const release = displayPending("c");
    const send = sendMessageAttempt("c", author, { content: "hallo" });
    const nonce = await posted();
    expect(attempts()[0]!.id).toBe(`tmp:${nonce}`);
    expect(shown()).toEqual(["old", `tmp:${nonce}`]);

    echo(nonce);
    expect(shown()).toEqual(["old", "server-1"]);

    answer.resolve(json(201, { ...row("server-1", "hallo"), nonce }));
    await expect(send).resolves.toMatchObject({ id: "server-1" });
    expect(shown()).toEqual(["old", "server-1"]);
    expect(attempts()).toEqual([]);
    release();
  });

  it("counts a send as saved when the event came and the answer got lost", async () => {
    const answer = held();
    routes(() => answer.promise);
    await login(user.email, "password");
    seed();
    const send = sendMessageAttempt("c", author, { content: "hallo" });
    echo(await posted());
    answer.resolve(json(502, { error: "upstream_failure" }));
    await expect(send).resolves.toMatchObject({ id: "server-1" });
    expect(attempts()).toEqual([]);
    expect(shown()).toEqual(["old", "server-1"]);
  });

  it("settles a queued send once its event arrives", async () => {
    routes(() => Promise.reject(new TypeError("network")));
    await login(user.email, "password");
    seed();
    const release = displayPending("c");
    const send = sendMessageAttempt("c", author, { content: "hallo" });
    await vi.waitFor(() =>
      expect(attempts()).toMatchObject([{ status: "queued" }]),
    );
    echo(attempts()[0]!.id.slice("tmp:".length));
    await expect(send).resolves.toMatchObject({ id: "server-1" });
    expect(attempts()).toEqual([]);
    expect(shown()).toEqual(["old", "server-1"]);
    release();
  });

  it("leaves rows alone for a nonce of another user or channel", async () => {
    const answer = held();
    routes(() => answer.promise);
    await login(user.email, "password");
    seed();
    const release = displayPending("c");
    const send = sendMessageAttempt("c", author, { content: "hallo" });
    const nonce = await posted();
    const stamp = takeStamp()!;
    applyChannelEvent(client, stamp.userId, stamp.generation, {
      t: "c",
      c: "c",
      i: "other",
      d: {
        ...row("other", "hallo"),
        author: { id: "b", name: "Bob", avatar_url: null },
        nonce,
      },
    });
    expect(shown()).toEqual(["old", "other", `tmp:${nonce}`]);
    answer.resolve(json(201, { ...row("server-1", "hallo"), nonce }));
    await send;
    release();
  });
});

describe("mention limits (GEL-154)", () => {
  const toasts = () => useToasts.getState().toasts.map((t) => t.message);

  it("keeps a send over the server's limit with its text and files, naming the limit", async () => {
    routes((key) => {
      if (key.endsWith("/attachments"))
        return json(200, {
          id: "attachment-1",
          upload_url: "https://objects.test/put",
          headers: {},
        });
      if (key.startsWith("PUT")) return new Response(null, { status: 200 });
      return json(422, {
        error: "too_many_mentions",
        message: "This server allows at most 20 mentions per message.",
        limit: 20,
      });
    });
    await login(user.email, "password");
    const files = [new File(["a"], "a.png", { type: "image/png" })];
    await sendMessageAttempt("c", author, {
      content: "<@b> <@c>",
      files,
    }).catch(() => undefined);

    expect(attempts()).toMatchObject([
      {
        content: "<@b> <@c>",
        files,
        status: "failed",
        retry: false,
        error: "Dieser Server erlaubt höchstens 20 Erwähnungen pro Nachricht.",
      },
    ]);
  });

  it("says when a sent message went out without @everyone", async () => {
    routes(() =>
      json(200, { ...row("server"), dropped_mentions: ["everyone"] }),
    );
    await login(user.email, "password");
    const client = new QueryClient();
    await new MutationObserver(
      client,
      sendMessageOptions(client, "c", author),
    ).mutate({ content: "@everyone Hallo" });

    expect(toasts()).toEqual([
      "@everyone und @here gehen 3-mal in 10 Minuten. Diese Nachricht wurde ohne sie gesendet.",
    ]);
  });

  it("says what an edit left out, in one notice", async () => {
    routes(() =>
      json(200, {
        ...row("one", "neu"),
        dropped_mentions: ["named", "everyone"],
      }),
    );
    await login(user.email, "password");
    const client = new QueryClient();
    await new MutationObserver(client, editMessageOptions(client, "c")).mutate({
      id: "one",
      content: "neu",
    });

    expect(toasts()).toEqual([
      "Nur die ersten 100 Erwähnungen wurden gesendet. @everyone und @here gehen 3-mal in 10 Minuten. Diese Nachricht wurde ohne sie gesendet.",
    ]);
  });
});
