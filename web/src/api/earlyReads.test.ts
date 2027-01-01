import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import html from "../../index.html?raw";
import type { SocketLike } from "../ws/client.ts";
import { PAGE_SIZE } from "../messages/rules.ts";
import { fakeServerDetail } from "../servers/fixtures.testing.ts";
import { fakeUser } from "../auth/user.testing.ts";

const SHARED = "gelabber:auth-generation";
const SERVER = "3d58ce20-fe80-4793-a0b2-21905baa60b3";
const CHANNEL = "67475177-3fb3-41aa-ac90-12483a6093f5";
const SESSION = "/api/auth/session";
const DETAIL = `/api/servers/${SERVER}?people_of=${CHANNEL}`;
const MESSAGES = `/api/channels/${CHANNEL}/messages?limit=50`;
const ada = fakeUser("ada", "Ada");
const bob = fakeUser("bob", "Bob");

const signedIn = (userId: string | null, generation = "g1") =>
  JSON.stringify({ generation, phase: "settled", userId });

type Answer = () => Response | Promise<Response>;
let storage: Map<string, string>;
let answers: Record<string, Answer>;
let sent: string[];

const page = (content = "hello") => ({
  has_more: false,
  messages: [
    {
      id: "m1",
      channel_id: CHANNEL,
      author: { id: "bob", name: "Bob", avatar_url: null },
      content,
      created_at: "2026-12-30T08:00:00Z",
      edited_at: null,
      reactions: [],
      mentions: [],
      mention_everyone: false,
      revision: 1,
      attachments: [],
    },
  ],
});

/** `response` as the browser gives it: its signal also ends a body that is
 * there in full and not read yet. */
async function cutBy(signal: AbortSignal | null | undefined, from: Response) {
  const bytes = new Uint8Array(await from.arrayBuffer());
  const body = new ReadableStream({
    start(controller) {
      controller.enqueue(bytes);
      controller.close();
      signal?.addEventListener("abort", () => controller.error(signal.reason));
    },
  });
  return new Response(body, from);
}

/** A document at `path`: runs the shell's inline script, then loads the app's
 * modules, as the browser does. */
async function load(path = `/s/${SERVER}/c/${CHANNEL}`) {
  vi.stubGlobal("location", { pathname: path });
  const inline = /<script>([\s\S]*?)<\/script>/.exec(html)![1];
  new Function(inline)();
  // The lock grants the session read a moment later.
  await new Promise((done) => setTimeout(done));
  const early = [...sent];
  const inTab = {
    ...(await import("./client.ts")),
    ...(await import("../auth/session.ts")),
    ...(await import("../servers/api.ts")),
    ...(await import("../messages/api.ts")),
    ...(await import("../ws/client.ts")),
  };
  const messages = async () =>
    (await inTab.listMessages(CHANNEL, { limit: PAGE_SIZE })).messages.map(
      (message) => message.content,
    );
  return { ...inTab, early, messages };
}

beforeEach(() => {
  vi.resetModules();
  storage = new Map([[SHARED, signedIn("ada")]]);
  sent = [];
  answers = {
    [SESSION]: () => Response.json({ user: ada, csrf_token: "c1" }),
    [DETAIL]: () =>
      Response.json(
        fakeServerDetail({ id: SERVER, name: "S", owner_id: "bob" }),
      ),
    [MESSAGES]: () => Response.json(page()),
  };
  const local = {
    getItem: (key: string) => storage.get(key) ?? null,
    setItem: (key: string, value: string) => void storage.set(key, value),
    removeItem: (key: string) => void storage.delete(key),
  };
  vi.stubGlobal("localStorage", local);
  vi.stubGlobal(
    "window",
    Object.assign(new EventTarget(), { localStorage: local }),
  );
  vi.stubGlobal("matchMedia", () => ({ matches: false }));
  vi.stubGlobal(
    "document",
    Object.assign(new EventTarget(), {
      documentElement: {
        dataset: {},
        style: { setProperty: () => {} },
        classList: { toggle: () => {} },
      },
      querySelector: () => null,
    }),
  );
  vi.stubGlobal("fetch", (url: string, init?: RequestInit) => {
    sent.push(url);
    return Promise.resolve()
      .then(() => answers[url]())
      .then((response) => cutBy(init?.signal, response));
  });
});
afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("reads the page starts before the app", () => {
  it("are the app's first reads, and none is sent twice", async () => {
    const tab = await load();
    expect(new Set(tab.early)).toEqual(new Set([SESSION, DETAIL, MESSAGES]));

    await tab.ensureSession();
    expect(tab.useSession.getState().user).toEqual(ada);
    await tab.getServerFor(SERVER, CHANNEL);
    expect(await tab.messages()).toEqual(["hello"]);
    expect(sent).toEqual(tab.early);
    expect(window.earlyReads).toBeUndefined();

    // Each answer serves once.
    answers[MESSAGES] = () => Response.json(page("newer"));
    expect(await tab.messages()).toEqual(["newer"]);
    expect(sent).toHaveLength(4);
  });

  it.each([
    ["on a device nobody used", undefined],
    ["when signed out", signedIn(null)],
    [
      "while a sign-in or sign-out runs",
      JSON.stringify({ generation: "g2", phase: "changing", userId: "ada" }),
    ],
    ["with unreadable storage", "{"],
  ])("do not start %s", async (_, shared) => {
    if (shared === undefined) storage.delete(SHARED);
    else storage.set(SHARED, shared);
    expect((await load()).early).toEqual([]);
  });

  it.each([
    "/",
    "/login",
    `/s/${SERVER}`,
    `/s/${SERVER}/c/..%2f..%2fme`,
    `/s/${SERVER}/c/${CHANNEL}x`,
    `/s/${"-".repeat(36)}/c/${CHANNEL}`,
  ])("name nothing from the address %s", async (path) => {
    expect((await load(path)).early).toEqual([SESSION]);
  });

  it("are sent again when no answer came", async () => {
    const good = { ...answers };
    const cut = () => Promise.reject(new TypeError("offline"));
    answers = { [SESSION]: cut, [DETAIL]: cut, [MESSAGES]: cut };
    const tab = await load();
    answers = good;
    await tab.ensureSession();
    expect(tab.useSession.getState().user).toEqual(ada);
    expect(await tab.messages()).toEqual(["hello"]);
  });

  it("serve a script that took longer to load than their time limit", async () => {
    const limits: AbortController[] = [];
    vi.spyOn(AbortSignal, "timeout").mockImplementation(() => {
      const limit = new AbortController();
      limits.push(limit);
      return limit.signal;
    });
    const tab = await load();
    expect(limits).toHaveLength(3);
    for (const limit of limits)
      limit.abort(new DOMException("too late", "TimeoutError"));

    await tab.ensureSession();
    expect(tab.useSession.getState().user).toEqual(ada);
    expect(await tab.messages()).toEqual(["hello"]);
    expect(sent).toEqual(tab.early);
  });

  it("cost a server in trouble no second request", async () => {
    const down = () => new Response("", { status: 503 });
    answers[MESSAGES] = down;
    const tab = await load();
    await tab.ensureSession();
    await expect(tab.messages()).rejects.toMatchObject({ status: 503 });
    expect(sent).toEqual(tab.early);
  });

  it("hold the cookie lock while the session is read", async () => {
    let answer = () => {};
    const held = new Promise<void>((resolve) => (answer = resolve));
    const session = answers[SESSION];
    answers[SESSION] = () => held.then(session);
    const tab = await load();
    // As another tab's sign-in does.
    const order: string[] = [];
    const signIn = tab.withSessionCookieLockForTests(() => {
      order.push("sign-in");
      return Promise.resolve();
    });
    await vi.waitFor(() => expect(sent).toContain(SESSION));
    order.push("session answered");
    answer();
    await signIn;
    expect(order).toEqual(["session answered", "sign-in"]);
  });

  it("sign the tab out when the session has expired", async () => {
    const refused = () =>
      Response.json({ error: "unauthenticated" }, { status: 401 });
    answers = {
      [SESSION]: () => Response.json({ user: null, csrf_token: "c1" }),
      [DETAIL]: refused,
      [MESSAGES]: refused,
    };
    const tab = await load();
    await tab.ensureSession();
    expect(tab.useSession.getState().status).toBe("anonymous");
    expect(sent).toEqual(tab.early);
  });

  it("never show an account's answers to the next one", async () => {
    const tab = await load();
    await vi.waitFor(() => expect(sent).toHaveLength(3));
    // Another tab signed Ada out and Bob in while this script loaded.
    storage.set(SHARED, signedIn("bob", "g2"));
    answers[SESSION] = () => Response.json({ user: bob, csrf_token: "c2" });
    answers[MESSAGES] = () => Response.json(page("for Bob"));
    await tab.ensureSession();
    expect(tab.useSession.getState().user).toEqual(bob);
    expect(await tab.messages()).toEqual(["for Bob"]);
  });

  it("are not shown once another tab signed out", async () => {
    const tab = await load();
    await tab.ensureSession();
    storage.set(SHARED, signedIn(null, "g2"));
    await expect(tab.messages()).rejects.toThrow("The session changed");
  });

  it("are not used once the live connection is open", async () => {
    const tab = await load();
    await tab.ensureSession();
    // Sent after the early read, before the subscribe: no event brings it.
    answers[MESSAGES] = () => Response.json(page("in between"));
    let open = () => {};
    const socket: SocketLike = {
      send: () => {},
      close: () => {},
      addEventListener: (type, listener) => {
        if (type === "open") open = () => listener({});
      },
      removeEventListener: () => {},
    };
    const gateway = new tab.Gateway({ url: "ws://test", open: () => socket });
    gateway.start();
    open();
    expect(await tab.messages()).toEqual(["in between"]);
    gateway.stop();
  });

  it("do not set the server's clock", async () => {
    answers[SESSION] = () =>
      Response.json(
        { user: ada, csrf_token: "c1" },
        { headers: { Date: new Date(Date.now() - 60_000).toUTCString() } },
      );
    const tab = await load();
    await tab.ensureSession();
    expect(Date.now() - tab.serverNow()).toBeLessThan(30_000);
  });
});
