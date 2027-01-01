// GEL-306: a message that did not go out only because the connection was
// missing goes by itself once it is back, exactly once and in order; it can
// be cancelled, and a text-only one survives a reload.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { login, resetSessionForTests } from "../auth/session.ts";
import { clearToasts } from "../components/toasts.ts";
import type { GatewayStatus } from "../ws/client.ts";
import { setFileName } from "./fileName.ts";
import {
  discardAttempt,
  displayPending,
  isUploading,
  resetPendingMessages,
  stopUpload,
  usePendingMessages,
} from "./pending.ts";
import { sendMessageAttempt, watchOutbox } from "./queries.ts";
import type { Message } from "./types.ts";
import { setVoice } from "./voiceMessage.ts";
import { fakeUser } from "../auth/user.testing.ts";
import { reportServerVersion } from "../serverVersion.ts";
import { stubLocalStorage } from "../storage.testing.ts";

const ada = fakeUser("a", "Ada", {
  email: "a@example.test",
  created_at: "2026-09-28T00:00:00Z",
});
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
const json = (status: number, body: unknown) => Response.json(body, { status });

/** A presign's answer. */
const link = (id: string) =>
  json(200, {
    id,
    upload_url: "https://objects.test/put",
    headers: {},
  });

type Post = { content: string; nonce: string };
/** Message POSTs as the server saw them, in order. */
let posts: Post[];
/** Whether the API can be reached. */
let up: boolean;
/** The answer of a reachable API to a message POST. */
let answer: (post: Post) => Response;
/** The uploads each message POST bound. */
let bound: string[][];
/** The file names upload links were asked for, in order. */
let presigned: string[];
/** The answer to a presign; null for the usual one. */
let presign: ((id: string) => Promise<Response>) | null;
/** The bytes that arrived, and the storage's answer to a PUT of them. */
let stores: string[];
let store: (bytes: string, signal: AbortSignal) => Promise<Response>;

/** What `localStorage` holds: it survives a reload, the tab's memory not. */
let stored: Record<string, string>;

beforeEach(() => {
  posts = [];
  bound = [];
  presigned = [];
  presign = null;
  stores = [];
  store = () => Promise.resolve(new Response(null, { status: 200 }));
  up = true;
  answer = (post) =>
    json(201, saved(`server-${post.content}`, post.content, post.nonce));
  stored = stubLocalStorage();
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
        const body = JSON.parse(String(init.body)) as Post & {
          attachment_ids?: string[];
        };
        bound.push(body.attachment_ids ?? []);
        const post = { content: body.content, nonce: body.nonce };
        posts.push(post);
        return Promise.resolve(answer(post));
      }
      if (key.endsWith("/attachments")) {
        const { filename } = JSON.parse(String(init.body)) as {
          filename: string;
        };
        const id = `upload-${presigned.push(filename)}`;
        return presign ? presign(id) : Promise.resolve(link(id));
      }
      if (key.startsWith("PUT"))
        return (init.body as File).text().then((bytes) => {
          stores.push(bytes);
          return store(bytes, init.signal!);
        });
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
    status: "connecting" as GatewayStatus,
    onStatus(listener: (status: GatewayStatus) => void) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    connect() {
      this.status = "open";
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

/** The connection drops in the middle of a PUT. */
const broken = () => Promise.reject(new TypeError("Failed to fetch"));
/** A PUT that goes on until it is stopped. */
const stalled = (_bytes: string, signal: AbortSignal) =>
  new Promise<Response>((_resolve, reject) => {
    signal.addEventListener("abort", () =>
      reject(new DOMException("Aborted", "AbortError")),
    );
  });
const two = () => [
  new File(["eins"], "eins.txt", { type: "text/plain" }),
  new File(["zwei"], "zwei.txt", { type: "text/plain" }),
];
const uploads = () =>
  usePendingMessages
    .getState()
    .byChannel.c?.flatMap((row) => row.attachments.map((file) => file.upload));

describe("an upload that breaks off (GEL-307)", () => {
  /** Only the queue's own timer brings the next try. */
  async function connected() {
    await login(ada.email, "password");
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const socket = gateway();
    const stop = watchOutbox(socket);
    socket.connect();
    return { socket, stop };
  }
  async function nextTry() {
    const before = stores.length;
    await vi.advanceTimersToNextTimerAsync();
    await vi.waitFor(() => {
      expect(stores.length).toBeGreaterThan(before);
      expect(attempts()[0]?.status).not.toBe("sending");
    });
  }

  it("goes again by itself while connected, without the files already up", async () => {
    const { stop } = await connected();
    store = (bytes) =>
      bytes === "zwei" && stores.length < 4
        ? broken()
        : Promise.resolve(new Response(null, { status: 200 }));
    const send = settled(
      sendMessageAttempt("c", author, { content: "A", files: two() }),
    );
    await vi.waitFor(() =>
      expect(attempts()).toMatchObject([{ status: "queued" }]),
    );
    const nonce = nonceOf("A");
    // Nothing goes up while it waits.
    expect(uploads()).toEqual(["done", "waiting"]);
    await nextTry();
    expect(attempts()).toMatchObject([{ status: "queued" }]);
    await nextTry();
    expect(await send).toMatchObject({ message: { id: "server-A" } });
    expect(stores).toEqual(["eins", "zwei", "zwei", "zwei"]);
    expect(posts).toEqual([{ content: "A", nonce }]);
    expect(bound).toEqual([["upload-1", "upload-4"]]);
    stop();
  });

  it("is not sent after the third break, and 'Erneut senden' starts over", async () => {
    const { stop } = await connected();
    store = broken;
    const send = settled(
      sendMessageAttempt("c", author, { content: "A", files: two() }),
    );
    await vi.waitFor(() =>
      expect(attempts()).toMatchObject([{ status: "queued" }]),
    );
    await nextTry();
    await nextTry();
    expect(await send).toMatchObject({ error: { name: "ApiError" } });
    const failed = {
      status: "failed",
      error: "Datei nicht hochgeladen.",
      retry: true,
    };
    expect(attempts()).toMatchObject([failed]);
    // No further try is due.
    expect(vi.getTimerCount()).toBe(0);
    expect(stores).toHaveLength(3);

    const again = settled(
      sendMessageAttempt("c", author, {
        content: "",
        attemptId: attempts()[0]!.id,
      }),
    );
    await vi.waitFor(() =>
      expect(attempts()).toMatchObject([{ status: "queued" }]),
    );
    await nextTry();
    expect(attempts()).toMatchObject([{ status: "queued" }]);
    await nextTry();
    await again;
    expect(attempts()).toMatchObject([failed]);
    expect(stores).toHaveLength(6);
    expect(posts).toEqual([]);
    stop();
  });

  it("goes again without a limit while nothing is connected (GEL-306)", async () => {
    const { socket, stop } = await connected();
    socket.status = "reconnecting";
    store = broken;
    const send = settled(
      sendMessageAttempt("c", author, { content: "A", files: two() }),
    );
    await vi.waitFor(() =>
      expect(attempts()).toMatchObject([{ status: "queued" }]),
    );
    for (let tries = 2; tries <= 5; tries += 1) {
      await nextTry();
      expect(stores).toHaveLength(tries);
      expect(attempts()).toMatchObject([{ status: "queued" }]);
    }
    store = () => Promise.resolve(new Response(null, { status: 200 }));
    socket.connect();
    expect(await send).toMatchObject({ message: { id: "server-A" } });
    stop();
  });
});

describe("an upload stopped with 'Abbrechen' (GEL-307)", () => {
  it("sends nothing, and sent again it keeps the files already up", async () => {
    await login(ada.email, "password");
    store = (bytes, signal) =>
      bytes === "zwei"
        ? stalled(bytes, signal)
        : Promise.resolve(new Response(null, { status: 200 }));
    const files = two();
    const send = settled(
      sendMessageAttempt("c", author, { content: "A", files }),
    );
    await vi.waitFor(() => expect(stores).toEqual(["eins", "zwei"]));
    const stopped = stopUpload(attempts()[0]!.id);
    expect(stopped).toMatchObject({ content: "A", files, status: "failed" });
    expect(await send).toHaveProperty("error");
    expect(attempts()).toEqual([stopped]);
    expect(stopped).toMatchObject({
      error: "Hochladen abgebrochen.",
      retry: true,
    });
    expect(posts).toEqual([]);

    store = () => Promise.resolve(new Response(null, { status: 200 }));
    await sendMessageAttempt("c", author, {
      content: "",
      attemptId: stopped!.id,
    });
    expect(stores).toEqual(["eins", "zwei", "zwei"]);
    expect(bound).toEqual([["upload-1", "upload-3"]]);
  });

  it("stays gone when the upload link arrives after it was discarded", async () => {
    await login(ada.email, "password");
    let arrive!: () => void;
    presign = (id) =>
      new Promise((resolve) => {
        arrive = () => resolve(link(id));
      });
    const send = settled(
      sendMessageAttempt("c", author, { content: "A", files: two() }),
    );
    await vi.waitFor(() => expect(presigned).toEqual(["eins.txt"]));
    const { id } = stopUpload(attempts()[0]!.id)!;
    discardAttempt(id);
    arrive();
    expect(await send).toMatchObject({ error: { name: "AbortError" } });
    expect(attempts()).toEqual([]);
    expect(usePendingMessages.getState().byChannel.c).toEqual([]);
    expect(stored).toEqual({});
    expect(stores).toEqual([]);
    expect(posts).toEqual([]);
  });

  it("also ends one that waits for the connection", async () => {
    await login(ada.email, "password");
    const socket = gateway();
    const stop = watchOutbox(socket);
    up = false;
    const send = settled(
      sendMessageAttempt("c", author, { content: "A", files: two() }),
    );
    await vi.waitFor(() =>
      expect(attempts()).toMatchObject([{ status: "queued" }]),
    );
    expect(stopUpload(attempts()[0]!.id)).toMatchObject({ content: "A" });
    expect(await send).toMatchObject({ error: { name: "AbortError" } });
    up = true;
    socket.connect();
    await marker();
    expect(posts.map((post) => post.content)).toEqual(["marker"]);
    stop();
  });

  it("is refused once the files are up and the message itself goes", async () => {
    await login(ada.email, "password");
    const open: boolean[] = [];
    answer = (post) => {
      open.push(isUploading(attempts()[0]!));
      expect(stopUpload(attempts()[0]!.id)).toBeUndefined();
      return json(201, saved("server-A", post.content, post.nonce));
    };
    await expect(
      sendMessageAttempt("c", author, { content: "A", files: two() }),
    ).resolves.toMatchObject({ id: "server-A" });
    expect(open).toEqual([false]);
  });

  it("uploads a file again that got another name since", async () => {
    await login(ada.email, "password");
    store = (bytes, signal) =>
      bytes === "zwei"
        ? stalled(bytes, signal)
        : Promise.resolve(new Response(null, { status: 200 }));
    const files = [
      new File(["null"], "null.txt", { type: "text/plain" }),
      ...two(),
    ];
    const send = settled(
      sendMessageAttempt("c", author, { content: "A", files }),
    );
    await vi.waitFor(() => expect(stores).toEqual(["null", "eins", "zwei"]));
    discardAttempt(stopUpload(attempts()[0]!.id)!.id);
    await send;
    setFileName(files[1]!, "neu.txt");
    store = () => Promise.resolve(new Response(null, { status: 200 }));
    await sendMessageAttempt("c", author, { content: "A", files });
    expect(presigned.slice(3)).toEqual(["neu.txt", "zwei.txt"]);
    expect(bound).toEqual([["upload-1", "upload-4", "upload-5"]]);
  });
});

describe("several files of one message", () => {
  beforeEach(() => reportServerVersion("0.34.0"));
  const named = (names: string[], bytes = 1) =>
    names.map(
      (name) =>
        new File([name.padEnd(bytes)], `${name}.txt`, { type: "text/plain" }),
    );
  /** PUTs the test ends itself, by the file's name. */
  function held() {
    const ends = new Map<string, (response: Promise<Response>) => void>();
    store = (bytes, signal) =>
      new Promise((resolve, reject) => {
        const name = bytes.trim();
        ends.set(name, (response) => {
          ends.delete(name);
          resolve(response);
        });
        signal.addEventListener("abort", () => {
          ends.delete(name);
          reject(new DOMException("Aborted", "AbortError"));
        });
      });
    const under = () => [...ends.keys()].toSorted();
    const end = (name: string, response = ok()) => ends.get(name)!(response);
    return { under, end };
  }
  const ok = () => Promise.resolve(new Response(null, { status: 200 }));
  const running = (names: string[], { under }: ReturnType<typeof held>) =>
    vi.waitFor(() => expect(under()).toEqual(names));

  it("go up together after the first, three at a time, and are sent in their order", async () => {
    await login(ada.email, "password");
    const puts = held();
    const send = sendMessageAttempt("c", author, {
      content: "A",
      files: named(["a", "b", "c", "d", "e"]),
    });
    await running(["a"], puts);
    expect(presigned).toEqual(["a.txt"]);
    puts.end("a");
    await running(["b", "c", "d"], puts);
    expect(uploads()).toEqual([
      "done",
      "uploading",
      "uploading",
      "uploading",
      "waiting",
    ]);
    puts.end("d");
    await running(["b", "c", "e"], puts);
    expect(uploads()).toEqual([
      "done",
      "uploading",
      "uploading",
      "done",
      "uploading",
    ]);
    for (const name of ["e", "c", "b"]) puts.end(name);
    await send;
    expect(presigned).toEqual(["a.txt", "b.txt", "c.txt", "d.txt", "e.txt"]);
    expect(bound).toEqual([
      ["upload-1", "upload-2", "upload-3", "upload-4", "upload-5"],
    ]);
  });

  it("go up one after another where they are large", async () => {
    await login(ada.email, "password");
    const puts = held();
    const send = sendMessageAttempt("c", author, {
      content: "A",
      files: [
        ...named(["a", "b", "c"], 600 * 1024),
        ...named(["d"], 100 * 1024),
      ],
    });
    await running(["a"], puts);
    puts.end("a");
    await running(["b"], puts);
    expect(presigned).toEqual(["a.txt", "b.txt"]);
    puts.end("b");
    await running(["c", "d"], puts);
    puts.end("c");
    puts.end("d");
    await send;
    expect(stores).toHaveLength(4);
  });

  it("go up one after another where the first took long", async () => {
    await login(ada.email, "password");
    const now = vi.spyOn(performance, "now").mockReturnValue(0);
    const puts = held();
    const send = sendMessageAttempt("c", author, {
      content: "A",
      files: named(["a", "b", "c"]),
    });
    for (const [at, name] of ["a", "b", "c"].entries()) {
      await running([name], puts);
      expect(presigned).toHaveLength(at + 1);
      now.mockReturnValue(1500 * (at + 1));
      puts.end(name);
    }
    await send;
    expect(stores).toEqual(["a", "b", "c"]);
  });

  it("are not sent twice when one of them breaks off", async () => {
    await login(ada.email, "password");
    const socket = gateway();
    const stop = watchOutbox(socket);
    const puts = held();
    const send = settled(
      sendMessageAttempt("c", author, {
        content: "A",
        files: named(["a", "b", "c", "d", "e"]),
      }),
    );
    await running(["a"], puts);
    puts.end("a");
    await running(["b", "c", "d"], puts);
    puts.end("b", broken());
    await running(["c", "d"], puts);
    // The others still go up: no retry overlaps them, and no file starts.
    socket.connect();
    expect(attempts()).toMatchObject([{ status: "sending" }]);
    puts.end("c");
    puts.end("d");
    await vi.waitFor(() =>
      expect(attempts()).toMatchObject([
        { status: "queued", stage: "upload", uploadedIds: ["upload-1"] },
      ]),
    );
    expect(uploads()).toEqual(["done", "waiting", "done", "done", "waiting"]);
    socket.connect();
    await running(["b"], puts);
    puts.end("b");
    await running(["e"], puts);
    puts.end("e");
    expect(await send).toHaveProperty("message");
    expect(stores).toEqual(["a", "b", "c", "d", "b", "e"]);
    expect(bound).toEqual([
      ["upload-1", "upload-5", "upload-3", "upload-4", "upload-6"],
    ]);
    stop();
  });

  it("go up one after another to a server that sorts them by upload", async () => {
    await login(ada.email, "password");
    reportServerVersion("0.33.0");
    const puts = held();
    const send = sendMessageAttempt("c", author, {
      content: "A",
      files: named(["a", "b", "c"]),
    });
    for (const name of ["a", "b", "c"]) {
      await running([name], puts);
      puts.end(name);
    }
    await send;
    expect(stores).toEqual(["a", "b", "c"]);
  });

  it("use the link of a broken upload again, while it is fresh", async () => {
    await login(ada.email, "password");
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date"] });
    const stop = watchOutbox(gateway());
    presign = (id) =>
      Promise.resolve(
        json(200, {
          id,
          upload_url: "https://objects.test/put",
          headers: {},
          expires_in: 600,
        }),
      );
    store = broken;
    const send = settled(
      sendMessageAttempt("c", author, { content: "A", files: named(["a"]) }),
    );
    const queued = (tries: number) =>
      vi.waitFor(() => {
        expect(stores).toHaveLength(tries);
        expect(attempts()).toMatchObject([{ status: "queued" }]);
      });
    await queued(1);
    await vi.advanceTimersToNextTimerAsync();
    await queued(2);
    expect(presigned).toHaveLength(1);
    vi.setSystemTime(Date.now() + 300_000);
    await vi.advanceTimersToNextTimerAsync();
    await queued(3);
    expect(presigned).toHaveLength(2);
    store = ok;
    await vi.advanceTimersToNextTimerAsync();
    expect(await send).toHaveProperty("message");
    expect(presigned).toHaveLength(2);
    expect(bound).toEqual([["upload-2"]]);
    stop();
  });

  it("go up one after another while another message's do too", async () => {
    await login(ada.email, "password");
    const puts = held();
    const sends = [["a", "b", "c", "d"], ["v"], ["x", "y", "z"]].map((names) =>
      sendMessageAttempt("c", author, {
        content: names[0]!,
        files: named(names),
      }),
    );
    await running(["a", "v", "x"], puts);
    puts.end("a");
    await running(["b", "v", "x"], puts);
    puts.end("x");
    await running(["b", "v", "y"], puts);
    puts.end("v");
    puts.end("y");
    await running(["b", "z"], puts);
    puts.end("z");
    await running(["b"], puts);
    puts.end("b");
    // Alone again.
    await running(["c", "d"], puts);
    puts.end("c");
    puts.end("d");
    await Promise.all(sends);
    expect(bound.toSorted((a, b) => a.length - b.length)).toMatchObject([
      { length: 1 },
      { length: 3 },
      { length: 4 },
    ]);
  });

  it("all stop when the account changes, and nothing is sent", async () => {
    await login(ada.email, "password");
    const puts = held();
    const send = settled(
      sendMessageAttempt("c", author, {
        content: "A",
        files: named(["a", "b", "c", "d", "e"]),
      }),
    );
    await running(["a"], puts);
    puts.end("a");
    await running(["b", "c", "d"], puts);
    await login(bob.email, "password");
    expect(puts.under()).toEqual([]);
    expect(await send).toMatchObject({ error: {} });
    store = ok;
    await marker(bobAuthor);
    expect(posts.map((post) => post.content)).toEqual(["marker"]);
    expect(presigned).not.toContain("e.txt");
    expect(attempts()).toEqual([]);
    expect(stored).toEqual({});
  });

  it("all stop with 'Abbrechen', and only the missing ones go up again", async () => {
    await login(ada.email, "password");
    const puts = held();
    const send = settled(
      sendMessageAttempt("c", author, {
        content: "A",
        files: named(["a", "b", "c", "d", "e"]),
      }),
    );
    await running(["a"], puts);
    puts.end("a");
    await running(["b", "c", "d"], puts);
    puts.end("c");
    await running(["b", "d", "e"], puts);
    const stopped = stopUpload(attempts()[0]!.id)!;
    expect(puts.under()).toEqual([]);
    expect(uploads()).toEqual([
      "done",
      "waiting",
      "done",
      "waiting",
      "waiting",
    ]);
    expect(await send).toHaveProperty("error");
    expect(attempts()).toEqual([stopped]);
    store = ok;
    await sendMessageAttempt("c", author, {
      content: "",
      attemptId: stopped.id,
    });
    expect(stores.slice(5).toSorted()).toEqual(["b", "d", "e"]);
    expect(bound).toEqual([
      ["upload-1", "upload-6", "upload-3", "upload-7", "upload-8"],
    ]);
  });

  it("say why the server refused one of them, and start no other", async () => {
    await login(ada.email, "password");
    const puts = held();
    presign = (id) =>
      Promise.resolve(
        id === "upload-3" ? json(429, { error: "quota_exceeded" }) : link(id),
      );
    const send = settled(
      sendMessageAttempt("c", author, {
        content: "A",
        files: named(["a", "b", "c", "d", "e", "f"]),
      }),
    );
    await running(["a"], puts);
    puts.end("a");
    await running(["b", "d"], puts);
    puts.end("b");
    puts.end("d");
    expect(await send).toMatchObject({ error: { code: "quota_exceeded" } });
    expect(attempts()).toMatchObject([
      { status: "failed", stage: "presign", retry: false },
    ]);
    expect(uploads()?.slice(0, 4)).toEqual(["done", "done", "waiting", "done"]);
    expect(presigned).not.toContain("f.txt");
    expect(posts).toEqual([]);
  });
});

describe("a voice message (GEL-309)", () => {
  it("is announced to the server with its length and waveform", async () => {
    await login(ada.email, "password");
    const voice = { duration_ms: 42_000, waveform: btoa("x".repeat(100)) };
    const file = new File(["a"], "Sprachnachricht.webm", {
      type: "audio/webm",
    });
    setVoice(file, voice);
    await sendMessageAttempt("c", author, { content: "", files: [file] });
    const [, init] = vi
      .mocked(fetch)
      .mock.calls.find(([url]) => String(url).endsWith("/attachments"))!;
    expect(JSON.parse(String(init!.body))).toMatchObject({ voice });
    expect(bound).toEqual([["upload-1"]]);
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
