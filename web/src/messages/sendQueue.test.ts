// GEL-306: a message that did not go out only because the connection was
// missing goes by itself once it is back, exactly once and in order; it can
// be cancelled, and a text-only one survives a reload.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { login, resetSessionForTests } from "../auth/session.ts";
import { clearToasts } from "../components/toasts.ts";
import type { GatewayStatus } from "../ws/client.ts";
import {
  discardAttempt,
  displayPending,
  resetPendingMessages,
  usePendingMessages,
} from "./pending.ts";
import { sendMessageAttempt, watchOutbox } from "./queries.ts";
import type { Message } from "./types.ts";

const ada = {
  id: "a",
  name: "Ada",
  email: "a@example.test",
  locale: "de",
  avatar_url: null,
  created_at: "2026-09-28T00:00:00Z",
};
const bob = { ...ada, id: "b", name: "Bob", email: "b@example.test" };
const author = { id: ada.id, name: ada.name, avatar_url: null };
const bobAuthor = { id: bob.id, name: bob.name, avatar_url: null };
const saved = (id: string, content: string, nonce: string): Message => ({
  id,
  content,
  nonce,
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

type Post = { content: string; nonce: string };
/** Message POSTs as the server saw them, in order. */
let posts: Post[];
/** Whether the API can be reached. */
let up: boolean;
/** The answer of a reachable API to a message POST. */
let answer: (post: Post) => Response;

/** What `localStorage` holds: it survives a reload, the tab's memory not. */
let stored: Record<string, string>;

beforeEach(() => {
  posts = [];
  up = true;
  answer = (post) =>
    json(201, saved(`server-${post.content}`, post.content, post.nonce));
  stored = {};
  vi.stubGlobal(
    "localStorage",
    new Proxy(
      {
        getItem: (key: string) => stored[key] ?? null,
        setItem: (key: string, value: string) => {
          stored[key] = value;
        },
        removeItem: (key: string) => {
          delete stored[key];
        },
      },
      {
        ownKeys: () => Object.keys(stored),
        getOwnPropertyDescriptor: () => ({
          enumerable: true,
          configurable: true,
        }),
      },
    ),
  );
  vi.stubGlobal(
    "fetch",
    vi.fn((url: RequestInfo | URL, init: RequestInit = {}) => {
      const key = `${init.method ?? "GET"} ${String(url)}`;
      if (key === "POST /api/auth/login") {
        const { email } = JSON.parse(String(init.body)) as { email: string };
        return Promise.resolve(
          json(200, { user: email === bob.email ? bob : ada, csrf_token: "t" }),
        );
      }
      if (!up) return Promise.reject(new TypeError("Failed to fetch"));
      if (key === "POST /api/channels/c/messages") {
        const body = JSON.parse(String(init.body)) as Post;
        const post = { content: body.content, nonce: body.nonce };
        posts.push(post);
        return Promise.resolve(answer(post));
      }
      if (key.endsWith("/attachments"))
        return Promise.resolve(
          json(200, {
            id: "upload",
            upload_url: "https://objects.test/put",
            headers: {},
          }),
        );
      if (key.startsWith("PUT"))
        return Promise.resolve(new Response(null, { status: 200 }));
      return Promise.resolve(json(200, null));
    }),
  );
  resetSessionForTests();
  resetPendingMessages();
  clearToasts();
});
afterEach(() => {
  vi.useRealTimers();
  resetSessionForTests();
  resetPendingMessages();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

/** A gateway whose connection the test reports. */
function gateway() {
  const listeners = new Set<(status: GatewayStatus) => void>();
  return {
    onStatus(listener: (status: GatewayStatus) => void) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    connect() {
      for (const listener of listeners) listener("open");
    },
  };
}

const attempts = () => Object.values(usePendingMessages.getState().attempts);
const nonceOf = (content: string) =>
  attempts()
    .find((attempt) => attempt.content === content)!
    .id.slice("tmp:".length);
/** Settles without failing the test, as a mutation's observer would. */
const settled = (send: Promise<Message>) =>
  send.then(
    (message) => ({ message }),
    (error: unknown) => ({ error }),
  );
/** One more message to the channel, once it went: it waits behind every
 *  send the queue still has, so whatever the queue sends goes before it. */
async function marker(as = author): Promise<void> {
  expect(
    await settled(sendMessageAttempt("c", as, { content: "marker" })),
  ).toMatchObject({ message: { id: "server-marker" } });
}

describe("sends kept from going by the connection", () => {
  it("wait in the queue and go in creation order once the gateway connects, each with its nonce", async () => {
    await login(ada.email, "password");
    // The backoff's next try never comes by itself: the gateway sends them.
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const socket = gateway();
    const stop = watchOutbox(socket);
    up = false;
    const first = settled(sendMessageAttempt("c", author, { content: "A" }));
    await vi.waitFor(() =>
      expect(attempts()).toMatchObject([{ content: "A", status: "queued" }]),
    );
    const second = settled(sendMessageAttempt("c", author, { content: "B" }));
    await vi.waitFor(() =>
      expect(attempts().map((attempt) => attempt.status)).toEqual([
        "queued",
        "queued",
      ]),
    );
    const nonces = { A: nonceOf("A"), B: nonceOf("B") };

    up = true;
    socket.connect();
    expect(await first).toMatchObject({ message: { id: "server-A" } });
    expect(await second).toMatchObject({ message: { id: "server-B" } });
    expect(posts).toEqual([
      { content: "A", nonce: nonces.A },
      { content: "B", nonce: nonces.B },
    ]);
    expect(attempts()).toEqual([]);
    stop();
    vi.useRealTimers();
  });

  it("do not let a new message of the channel overtake them", async () => {
    await login(ada.email, "password");
    up = false;
    const first = settled(sendMessageAttempt("c", author, { content: "A" }));
    await vi.waitFor(() =>
      expect(attempts()).toMatchObject([{ status: "queued" }]),
    );
    // The connection is back, and nothing said so yet.
    up = true;
    const second = settled(sendMessageAttempt("c", author, { content: "B" }));
    await first;
    await second;
    expect(posts.map((post) => post.content)).toEqual(["A", "B"]);
  });

  it("are sent nothing of once cancelled", async () => {
    await login(ada.email, "password");
    const socket = gateway();
    const stop = watchOutbox(socket);
    up = false;
    const send = settled(sendMessageAttempt("c", author, { content: "A" }));
    await vi.waitFor(() =>
      expect(attempts()).toMatchObject([{ status: "queued" }]),
    );
    discardAttempt(attempts()[0]!.id);
    expect(await send).toMatchObject({ error: { name: "AbortError" } });
    expect(usePendingMessages.getState().byChannel.c ?? []).toEqual([]);
    up = true;
    socket.connect();
    await marker();
    expect(posts.map((post) => post.content)).toEqual(["marker"]);
    expect(stored).toEqual({});
    stop();
  });
});

describe("a send whose answer got lost", () => {
  it("goes again with its nonce and shows the saved message once", async () => {
    await login(ada.email, "password");
    const socket = gateway();
    const stop = watchOutbox(socket);
    const release = displayPending("c");
    // Saved, but the answer never arrives; the repeat gets the saved row.
    answer = (post) => {
      if (posts.length === 1) throw new TypeError("Failed to fetch");
      return json(200, saved("server-1", post.content, post.nonce));
    };
    const send = settled(sendMessageAttempt("c", author, { content: "A" }));
    await vi.waitFor(() =>
      expect(attempts()).toMatchObject([{ status: "queued" }]),
    );
    socket.connect();
    expect(await send).toMatchObject({ message: { id: "server-1" } });
    expect(posts).toHaveLength(2);
    expect(posts[1]!.nonce).toBe(posts[0]!.nonce);
    expect(
      usePendingMessages.getState().byChannel.c?.map((row) => row.id),
    ).toEqual(["server-1"]);
    expect(attempts()).toEqual([]);
    release();
    stop();
  });
});

describe("a send the server refused", () => {
  it.each([
    ["no permission", json(403, { error: "forbidden" })],
    [
      "too long",
      json(422, {
        error: "validation_failed",
        fields: { content: "too_long" },
      }),
    ],
  ])("keeps its error and is never sent again: %s", async (_name, refusal) => {
    await login(ada.email, "password");
    const socket = gateway();
    const stop = watchOutbox(socket);
    const created = answer;
    answer = (post) => (post.content === "A" ? refusal : created(post));
    expect(
      await settled(sendMessageAttempt("c", author, { content: "A" })),
    ).toMatchObject({ error: { name: "ApiError" } });
    expect(attempts()).toMatchObject([{ status: "failed" }]);
    socket.connect();
    await marker();
    expect(posts.map((post) => post.content)).toEqual(["A", "marker"]);
    expect(attempts()).toMatchObject([{ content: "A", status: "failed" }]);
    stop();
  });

  it("is not sent again to a peer the user blocks", async () => {
    await login(ada.email, "password");
    const socket = gateway();
    const stop = watchOutbox(socket);
    const created = answer;
    answer = (post) =>
      post.content === "A" ? json(403, { error: "blocked" }) : created(post);
    await settled(sendMessageAttempt("c", author, { content: "A" }));
    expect(attempts()).toEqual([]);
    socket.connect();
    await marker();
    expect(posts.map((post) => post.content)).toEqual(["A", "marker"]);
    stop();
  });
});

describe("after a reload", () => {
  /** What a reload keeps: storage, not this tab's memory. */
  async function reload(): Promise<void> {
    const kept = { ...stored };
    resetSessionForTests();
    Object.assign(stored, kept);
    await login(ada.email, "password");
  }

  it("sends a text-only message that waited, with its nonce", async () => {
    await login(ada.email, "password");
    up = false;
    void settled(sendMessageAttempt("c", author, { content: "A" }));
    await vi.waitFor(() =>
      expect(attempts()).toMatchObject([{ status: "queued" }]),
    );
    const nonce = nonceOf("A");

    await reload();
    expect(attempts()).toMatchObject([{ content: "A", status: "queued" }]);
    expect(
      usePendingMessages.getState().byChannel.c?.map((row) => row.content),
    ).toEqual(["A"]);
    up = true;
    const socket = gateway();
    const stop = watchOutbox(socket);
    await vi.waitFor(() => expect(attempts()).toEqual([]));
    expect(posts).toEqual([{ content: "A", nonce }]);
    expect(stored).toEqual({});
    stop();
  });

  // A v0.18 tab kept a bind whose answer got lost as `uncertain`
  // (remove in v0.20).
  it("sends a message an older tab kept as uncertain, with its nonce", async () => {
    await login(ada.email, "password");
    up = false;
    void settled(sendMessageAttempt("c", author, { content: "A" }));
    await vi.waitFor(() =>
      expect(attempts()).toMatchObject([{ status: "queued" }]),
    );
    const nonce = nonceOf("A");
    for (const [key, value] of Object.entries(stored))
      stored[key] = JSON.stringify({
        ...JSON.parse(value),
        status: "uncertain",
        error: "Nachricht speichern fehlgeschlagen.",
      });

    await reload();
    expect(attempts()).toMatchObject([
      { content: "A", status: "queued", error: undefined },
    ]);
    up = true;
    const stop = watchOutbox(gateway());
    await vi.waitFor(() => expect(attempts()).toEqual([]));
    expect(posts).toEqual([{ content: "A", nonce }]);
    expect(stored).toEqual({});
    stop();
  });

  it("keeps the text of a message with files and says the files are lost", async () => {
    await login(ada.email, "password");
    up = false;
    void settled(
      sendMessageAttempt("c", author, {
        content: "Bild",
        files: [new File(["a"], "urlaub.png", { type: "image/png" })],
      }),
    );
    await vi.waitFor(() =>
      expect(attempts()).toMatchObject([{ status: "queued" }]),
    );

    await reload();
    expect(attempts()).toMatchObject([
      {
        content: "Bild",
        files: [],
        status: "failed",
        retry: false,
        error: "Die Anhänge gingen beim Neuladen verloren: urlaub.png.",
      },
    ]);
    up = true;
    const stop = watchOutbox(gateway());
    await marker();
    expect(posts.map((post) => post.content)).toEqual(["marker"]);
    discardAttempt(attempts()[0]!.id);
    expect(stored).toEqual({});
    stop();
  });
});

describe("another account", () => {
  it("never sees or sends the previous account's waiting messages", async () => {
    await login(ada.email, "password");
    up = false;
    const send = settled(sendMessageAttempt("c", author, { content: "A" }));
    await vi.waitFor(() =>
      expect(attempts()).toMatchObject([{ status: "queued" }]),
    );
    await login(bob.email, "password");
    expect(await send).toMatchObject({ error: { name: "AbortError" } });
    expect(attempts()).toEqual([]);
    expect(usePendingMessages.getState().byChannel).toEqual({});
    // As with drafts, the device keeps no unsent text of an account that left.
    expect(stored).toEqual({});
    up = true;
    const socket = gateway();
    const stop = watchOutbox(socket);
    socket.connect();
    await marker(bobAuthor);
    expect(posts.map((post) => post.content)).toEqual(["marker"]);
    stop();
  });
});
