/* global Event, EventTarget, Response, Request, URL, AbortSignal, btoa, setTimeout */
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { PUSH_CHOICE_CACHE, PUSH_CHOICE_URL } from "./push.ts";

const source = readFileSync(
  new URL("../../public/sw.js", import.meta.url),
  "utf8",
);
const offlinePage = readFileSync(
  new URL("../../public/offline.html", import.meta.url),
  "utf8",
);
// Every address the router knows, with its parameters filled in. The worker
// cannot import the route table and keeps a pattern of its own (APP_PAGE).
const appPages = [
  ...readFileSync(new URL("../routes.tsx", import.meta.url), "utf8").matchAll(
    /\bpath:\s*"(\/[^"]*)"/g,
  ),
].map(([, path]) => path.replace(/\$\w+/g, "x1"));
const origin = "https://gelabber.example";
// The cache name under which browsers keep their copy of offline.html, and
// the page it was last raised for. See the test at the end of this file.
const OFFLINE_CACHE = "gelabber-pwa-offline-v7";
const OFFLINE_PAGE_SHA256 =
  "64ccae440d378ac6fc297c2a1e815f44cf5187d7dd07fb91401b2a35267094ce";

function appWindow(path, state = {}) {
  const client = {
    url: new URL(path, origin).href,
    focused: false,
    visibilityState: "hidden",
    postMessage: vi.fn(),
    focus: vi.fn(async () => client),
    ...state,
  };
  return client;
}

/** The offline page as the worker shows it at `pathname`, with its last
 * script, the one that retries, run. */
function openOffline(pathname) {
  const script = [...offlinePage.matchAll(/<script>(.*?)<\/script>/gs)].at(-1);
  const taps = [];
  const window = new EventTarget();
  const document = Object.assign(new EventTarget(), {
    hidden: false,
    querySelectorAll: (selector) =>
      selector === ".retry"
        ? [
            {
              addEventListener: (type, tap) =>
                type === "click" && taps.push(tap),
            },
          ]
        : [],
  });
  const location = { pathname, reload: vi.fn(), replace: vi.fn() };
  const serviceWorker = new EventTarget();
  const navigator = { onLine: false, serviceWorker };
  runInNewContext(script[1], {
    addEventListener: window.addEventListener.bind(window),
    document,
    location,
    navigator,
  });
  return {
    ...location,
    window,
    tap() {
      const event = { preventDefault: vi.fn() };
      taps.forEach((tap) => tap(event));
      return event;
    },
    tell(data) {
      serviceWorker.dispatchEvent(
        Object.assign(new Event("message"), { data }),
      );
    },
    comeBack({ onLine }) {
      navigator.onLine = onLine;
      document.dispatchEvent(new Event("visibilitychange"));
    },
  };
}

function worker({
  windows = [],
  notifications = [],
  endpoint,
  pushChoice,
} = {}) {
  const handlers = new Map();
  const shown = [];
  // On screen until closed, as `getNotifications` lists them.
  const put = (notification) => {
    const entry = {
      ...notification,
      close: vi.fn(() => {
        const at = shown.indexOf(entry);
        if (at >= 0) shown.splice(at, 1);
      }),
    };
    shown.push(entry);
  };
  notifications.forEach(put);
  const showNotification = vi.fn(async (title, options) => {
    put({ title, ...options });
  });
  const getNotifications = vi.fn(async ({ tag } = {}) =>
    shown.filter((n) => tag === undefined || n.tag === tag),
  );
  const entries = new Map();
  const subscribe = vi.fn();
  const fetch = vi.fn().mockResolvedValue(new Response("public offline page"));
  const add = vi.fn(async (request) => {
    entries.set(new URL(request.url).pathname, await fetch(request));
  });
  const claim = vi.fn().mockResolvedValue(undefined);
  const matchAll = vi.fn(async () => windows);
  const openWindow = vi.fn().mockResolvedValue(null);
  const deleteCache = vi.fn().mockResolvedValue(true);
  const names = [
    "gelabber-pwa-offline-v0",
    "gelabber-pwa-offline-v1",
    OFFLINE_CACHE,
    "unrelated-cache",
  ];
  runInNewContext(source, {
    self: {
      location: { origin },
      clients: {
        claim,
        matchAll,
        openWindow,
        get: async (id) => windows.find((client) => client.id === id),
      },
      registration: {
        showNotification,
        getNotifications,
        pushManager: {
          getSubscription: async () => (endpoint ? { endpoint } : null),
          subscribe,
        },
      },
      addEventListener: (name, handler) => handlers.set(name, handler),
    },
    caches: {
      open: async (name) => ({
        add,
        match: async (path) =>
          name === PUSH_CHOICE_CACHE
            ? path === PUSH_CHOICE_URL && pushChoice
              ? Response.json(pushChoice)
              : undefined
            : entries.get(path),
      }),
      keys: async () => names,
      delete: deleteCache,
    },
    fetch,
    URL,
    AbortSignal,
    btoa,
    // Looked up at the call: fake timers of a test apply.
    setTimeout: (...args) => setTimeout(...args),
    Request: class extends Request {
      constructor(path, init) {
        super(new URL(path, origin), init);
      }
    },
    Response,
  });
  async function lifecycle(name) {
    let pending;
    handlers.get(name)({
      waitUntil: (value) => {
        pending = value;
      },
    });
    await pending;
  }
  function navigate(path, mode = "navigate", method = "GET") {
    let response;
    handlers.get("fetch")({
      request: { url: new URL(path, origin).href, mode, method },
      resultingClientId: "loading",
      waitUntil: () => {},
      respondWith: (value) => {
        response = value;
      },
    });
    return response;
  }
  // `action`: the notification's action that was used, if any.
  async function tap(data, action = "") {
    let pending;
    const close = vi.fn();
    handlers.get("notificationclick")({
      action,
      notification: { data, close },
      waitUntil: (value) => {
        pending = value;
      },
    });
    await pending;
    return close;
  }
  // `proposed`: the notification a browser built from a declarative push
  // message; it then hands the worker no data.
  async function push(data, proposed) {
    let pending;
    handlers.get("push")({
      notification: proposed ?? null,
      data: proposed
        ? null
        : {
            json: () => (typeof data === "string" ? JSON.parse(data) : data),
          },
      waitUntil: (value) => {
        pending = value;
      },
    });
    await pending;
  }
  async function subscriptionChange(event) {
    let pending;
    handlers.get("pushsubscriptionchange")({
      ...event,
      waitUntil: (value) => {
        pending = value;
      },
    });
    await pending;
  }
  return {
    lifecycle,
    navigate,
    tap,
    push,
    subscriptionChange,
    subscribe,
    showNotification,
    shown,
    fetch,
    add,
    claim,
    matchAll,
    openWindow,
    deleteCache,
    entries,
  };
}

describe("PWA offline worker", () => {
  it("precaches only the public offline document, with a fresh network request", async () => {
    const w = worker();
    await w.lifecycle("install");
    expect(w.add).toHaveBeenCalledOnce();
    expect(w.add.mock.calls[0][0].cache).toBe("reload");
    expect([...w.entries.keys()]).toEqual(["/offline.html"]);
  });

  it("deletes only obsolete caches owned by this feature", async () => {
    const w = worker();
    await w.lifecycle("activate");
    expect(w.deleteCache.mock.calls).toEqual([
      ["gelabber-pwa-offline-v0"],
      ["gelabber-pwa-offline-v1"],
    ]);
    expect(w.claim).toHaveBeenCalledOnce();
  });

  it("passes live app documents through without caching them", async () => {
    const w = worker();
    const network = new Response("fresh app shell");
    w.fetch.mockResolvedValue(network);
    expect(await w.navigate("/s/server/c/channel")).toBe(network);
    expect(w.add).not.toHaveBeenCalled();
  });

  // A page the pattern in sw.js leaves out gets the browser's error page when
  // the connection is gone, and a notification tap cannot lead to it.
  it("knows every route of the app as an app page", async () => {
    // Fails first if routes.tsx no longer spells its paths this way.
    expect(appPages).toEqual(
      expect.arrayContaining([
        "/",
        "/login",
        "/register",
        "/profile",
        "/settings",
        "/invite/x1",
        "/s/x1/c/x1",
        "/d/x1",
      ]),
    );
    const w = worker();
    await w.lifecycle("install");
    w.fetch.mockRejectedValue(new TypeError("offline"));
    for (const path of appPages) {
      expect(await w.navigate(path), `offline at ${path}`).toBe(
        w.entries.get("/offline.html"),
      );
      await w.tap({ path, user: "user-1" });
      expect(w.openWindow, `tap to ${path}`).toHaveBeenLastCalledWith(path);
    }
  });

  it("never substitutes HTML for API, media, uploads or static resources", async () => {
    const w = worker();
    for (const path of [
      "/api",
      "/api/auth/session",
      "/ws",
      "/media/ready",
      "/health",
      "/ready",
      "/bucket/file.png",
      "/assets/app.js",
      "/icons/icon-192.png",
      "https://objects.example/file",
    ]) {
      expect(w.navigate(path)).toBeUndefined();
    }
    expect(w.navigate("/", "cors")).toBeUndefined();
    expect(w.navigate("/", "navigate", "POST")).toBeUndefined();
    expect(w.fetch).not.toHaveBeenCalled();
  });

  it("takes what was shared, and nothing else that is posted (GEL-348)", async () => {
    const app = worker();
    // No IndexedDB here: stored shares are in share/store.browser.test.tsx.
    const answer = await app.navigate("/share", "navigate", "POST");
    expect(answer.status).toBe(303);
    expect(answer.headers.get("Location")).toBe(`${origin}/share?failed=true`);
    for (const [path, mode] of [
      ["/share", "cors"],
      ["https://other.example/share", "navigate"],
      ["/share/more", "navigate"],
      ["/api/share", "navigate"],
      ["/", "navigate"],
    ])
      expect(app.navigate(path, mode, "POST"), `${path} ${mode}`).toBe(
        undefined,
      );
    expect(app.fetch).not.toHaveBeenCalled();
  });

  it("preserves HTTP failures instead of disguising them as offline success", async () => {
    const w = worker();
    const unavailable = new Response("upstream unavailable", { status: 503 });
    w.fetch.mockResolvedValue(unavailable);
    expect(await w.navigate("/")).toBe(unavailable);
  });

  describe("on a line that connects but never answers", () => {
    beforeEach(() => vi.useFakeTimers());
    afterEach(() => vi.useRealTimers());

    async function silent() {
      const page = appWindow("/s/server/c/channel", { id: "loading" });
      const w = worker({ windows: [page] });
      await w.lifecycle("install");
      // The page's request and, once that took too long, the worker's own.
      const requests = [];
      w.fetch.mockImplementation(
        () => new Promise((answer, fail) => requests.push({ answer, fail })),
      );
      return { w, page, requests };
    }

    it("shows the offline page after 15 s", async () => {
      const { w } = await silent();
      let shown;
      void w.navigate("/s/server/c/channel").then((r) => (shown = r));
      await vi.advanceTimersByTimeAsync(14_999);
      expect(shown).toBeUndefined();
      await vi.advanceTimersByTimeAsync(1);
      expect(shown).toBe(w.entries.get("/offline.html"));
    });

    it("passes on an answer that takes long, and asks no further", async () => {
      const { w, page, requests } = await silent();
      const response = w.navigate("/s/server/c/channel");
      await vi.advanceTimersByTimeAsync(14_000);
      const network = new Response("app shell");
      requests[0].answer(network);
      expect(await response).toBe(network);
      await vi.advanceTimersByTimeAsync(5_000);
      expect(requests).toHaveLength(1);
      expect(page.postMessage).not.toHaveBeenCalled();
    });

    it("has the offline page load again once the server answers after all", async () => {
      const { w, page, requests } = await silent();
      const response = w.navigate("/s/server/c/channel");
      await vi.advanceTimersByTimeAsync(15_000);
      await response;
      // As Chromium does once the offline page is there.
      requests[0].fail(new TypeError("cancelled"));
      await vi.advanceTimersByTimeAsync(5_000);
      expect(page.postMessage).not.toHaveBeenCalled();
      requests[1].answer(new Response(null));
      await vi.advanceTimersByTimeAsync(0);
      expect(page.postMessage).toHaveBeenCalledOnce();

      const offline = openOffline("/s/server/c/channel");
      offline.tell({ type: "something else" });
      expect(offline.reload).not.toHaveBeenCalled();
      offline.tell(page.postMessage.mock.calls[0][0]);
      expect(offline.reload).toHaveBeenCalledOnce();
    });

    // Else a page that fails at once while the server answers would load
    // again and again.
    it("does not have it load again when the connection failed", async () => {
      const { w, requests } = await silent();
      const response = w.navigate("/s/server/c/channel");
      requests[0].fail(new TypeError("offline"));
      expect(await response).toBe(w.entries.get("/offline.html"));
      await vi.advanceTimersByTimeAsync(20_000);
      expect(requests).toHaveLength(1);
    });
  });

  it("returns a network error if the offline cache is unavailable", async () => {
    const w = worker();
    w.fetch.mockRejectedValue(new TypeError("offline"));
    expect((await w.navigate("/"))?.type).toBe("error");
  });

  it("refetches the offline page whenever that page changes", () => {
    // Browsers keep offline.html under the cache name in sw.js and only fetch
    // it again when that name changes. After editing offline.html, raise
    // CACHE_NAME in public/sw.js, then record the new name and hash above.
    const version = OFFLINE_CACHE.replace("gelabber-pwa-offline-", "");
    expect(source).toContain(
      "const CACHE_NAME = `${CACHE_PREFIX}" + version + "`;",
    );
    expect(
      createHash("sha256")
        .update(offlinePage.replaceAll("\r\n", "\n"))
        .digest("hex"),
    ).toBe(OFFLINE_PAGE_SHA256);
  });

  it("retries the address the user wanted, not the start page", () => {
    const link = openOffline("/s/srv/c/chan");
    const tap = link.tap();
    expect(tap.preventDefault).toHaveBeenCalledOnce();
    expect(link.reload).toHaveBeenCalledOnce();

    const online = openOffline("/s/srv/c/chan");
    online.window.dispatchEvent(new Event("online"));
    expect(online.reload).toHaveBeenCalledOnce();

    // Back from the background: only once there is a connection.
    const suspended = openOffline("/s/srv/c/chan");
    suspended.comeBack({ onLine: false });
    expect(suspended.reload).not.toHaveBeenCalled();
    suspended.comeBack({ onLine: true });
    expect(suspended.reload).toHaveBeenCalledOnce();

    for (const { replace } of [link, online, suspended])
      expect(replace).not.toHaveBeenCalled();

    // Opened by its own address there is nothing to go back to.
    const itself = openOffline("/offline.html");
    itself.tap();
    expect(itself.replace).toHaveBeenCalledExactlyOnceWith("/");
    expect(itself.reload).not.toHaveBeenCalled();

    // Without the script the links lead to the same address.
    expect(offlinePage).not.toContain('href="/"');
  });
});

describe("PWA notification taps", () => {
  const data = { path: "/s/srv/c/chan", user: "user-1" };
  const message = { type: "gelabber:open-conversation", ...data };

  it("brings the running app to the conversation without reloading it", async () => {
    const background = appWindow("/d/other");
    const visible = appWindow("/settings", { visibilityState: "visible" });
    const w = worker({ windows: [background, visible] });
    const close = await w.tap(data);
    expect(close).toHaveBeenCalledOnce();
    expect(w.matchAll).toHaveBeenCalledWith({
      type: "window",
      includeUncontrolled: true,
    });
    expect(visible.postMessage).toHaveBeenCalledExactlyOnceWith(message);
    expect(visible.focus).toHaveBeenCalledOnce();
    expect(background.postMessage).not.toHaveBeenCalled();
    expect(w.openWindow).not.toHaveBeenCalled();
  });

  it("prefers the focused window and survives a refused focus", async () => {
    const visible = appWindow("/", { visibilityState: "visible" });
    const focused = appWindow("/s/srv/c/chan", {
      visibilityState: "visible",
      focused: true,
      focus: vi.fn().mockRejectedValue(new Error("not allowed")),
    });
    const w = worker({ windows: [visible, focused] });
    await w.tap(data);
    expect(focused.postMessage).toHaveBeenCalledExactlyOnceWith(message);
    expect(visible.postMessage).not.toHaveBeenCalled();
  });

  it("opens the conversation in a new window when the app is closed", async () => {
    // A tab that only shows an attachment is on this origin but is not the app.
    const attachment = appWindow("/api/attachments/1", {
      visibilityState: "visible",
    });
    const w = worker({ windows: [attachment] });
    await w.tap(data);
    expect(w.openWindow).toHaveBeenCalledExactlyOnceWith("/s/srv/c/chan");
    expect(attachment.postMessage).not.toHaveBeenCalled();
    await w.tap({ path: "/d/dm-1", user: "user-1" });
    expect(w.openWindow).toHaveBeenLastCalledWith("/d/dm-1");
  });

  // GEL-511: a voice channel's chat message opens the chat, in the
  // running app and in a new window. No other fragment is passed on.
  it("keeps the fragment that opens a voice channel's chat", async () => {
    const voiceChat = { path: "/s/srv/c/lounge#chat", user: "user-1" };
    const visible = appWindow("/d/other", { visibilityState: "visible" });
    const running = worker({ windows: [visible] });
    await running.tap(voiceChat);
    expect(visible.postMessage).toHaveBeenCalledExactlyOnceWith({
      type: "gelabber:open-conversation",
      ...voiceChat,
    });
    const w = worker();
    await w.tap(voiceChat);
    expect(w.openWindow).toHaveBeenLastCalledWith("/s/srv/c/lounge#chat");
    for (const [path, target] of [
      ["/s/srv/c/lounge#other", "/s/srv/c/lounge"],
      ["/d/dm-1#chat", "/d/dm-1"],
      ["/settings#chat", "/settings"],
    ]) {
      await w.tap({ path, user: "user-1" });
      expect(w.openWindow, path).toHaveBeenLastCalledWith(target);
    }
  });

  it("keeps the fragment that answers a ring (GEL-202)", async () => {
    const w = worker();
    for (const [path, target] of [
      ["/s/srv/c/lounge#ring", "/s/srv/c/lounge#ring"],
      // A conversation's call (GEL-322); it has no chat to open.
      ["/d/dm-1#ring", "/d/dm-1#ring"],
      ["/d/dm-1#chat", "/d/dm-1"],
    ]) {
      await w.tap({ path, user: "user-1" });
      expect(w.openWindow, path).toHaveBeenLastCalledWith(target);
    }
  });

  it("keeps the fragment that opens the join requests (GEL-146)", async () => {
    const w = worker();
    for (const [path, target] of [
      [
        "/s/srv/settings#server-settings-beitrittsanfragen",
        "/s/srv/settings#server-settings-beitrittsanfragen",
      ],
      ["/s/srv/settings#other", "/s/srv/settings"],
      ["/settings#server-settings-beitrittsanfragen", "/settings"],
      // One's own requests (GEL-150).
      ["/join-requests", "/join-requests"],
    ]) {
      await w.tap({ path, user: "user-1" });
      expect(w.openWindow, path).toHaveBeenLastCalledWith(target);
    }
  });

  // GEL-120: a reminder leads to its message; no other parameter is
  // passed on.
  it("keeps the message a reminder leads to", async () => {
    const w = worker();
    for (const [path, target] of [
      ["/d/dm-1?m=m-1", "/d/dm-1?m=m-1"],
      ["/s/srv/c/chan?m=m-1", "/s/srv/c/chan?m=m-1"],
      ["/s/srv/c/lounge?m=m-1#chat", "/s/srv/c/lounge?m=m-1#chat"],
      ["/d/dm-1?m=m-1&next=%2Fx", "/d/dm-1?m=m-1"],
      ["/d/dm-1?m=%2Fx", "/d/dm-1"],
      ["/settings?m=m-1", "/settings"],
    ]) {
      await w.tap({ path, user: "user-1" });
      expect(w.openWindow, path).toHaveBeenLastCalledWith(target);
    }
  });

  it("never opens an address outside the app from notification data", async () => {
    for (const bad of [
      { path: "https://evil.example/d/x" },
      { path: "//evil.example/d/x" },
      { path: "/api/auth/logout" },
      { path: 7 },
      {},
      null,
      undefined,
    ]) {
      const w = worker();
      await w.tap(bad);
      expect(w.openWindow).toHaveBeenCalledExactlyOnceWith("/");
    }
  });
});

describe("PWA push", () => {
  const message = {
    title: "Ada · #allgemein",
    body: "@Bob schau mal",
    path: "/s/s1/c/c1",
    user: "u1",
    channel: "c1",
    message: "m2",
    at: "2026-10-17T10:00:00.000002Z",
  };
  // As the server sends it (backend/api/src/push, `Payload::encode`): a
  // declarative push message, the fields under `notification.data`.
  const declarative = ({ title, body, recall, ...data }) => ({
    web_push: 8030,
    notification: { title, body, data: recall ? { ...data, recall } : data },
  });

  it("shows it with a visible window of the app too", async () => {
    const w = worker({
      windows: [appWindow("/d/c1", { visibilityState: "visible" })],
    });
    await w.push(declarative(message));
    expect(w.showNotification).toHaveBeenCalledOnce();
  });

  it("shows what a window showed, or a newer one, again quietly", async () => {
    for (const data of [
      { message: "m2", at: message.at },
      { message: "m3", at: "2026-10-17T10:00:00.000003Z" },
    ]) {
      const w = worker({
        windows: [appWindow("/d/c1")],
        notifications: [
          {
            title: "Ada · #allgemein",
            body: "vorher",
            tag: "gelabber:u1:c1",
            data,
          },
        ],
      });
      await w.push(declarative(message));
      expect(w.showNotification).toHaveBeenCalledExactlyOnceWith(
        "Ada · #allgemein",
        {
          body: "vorher",
          tag: "gelabber:u1:c1",
          silent: true,
          icon: "/icons/icon-192.png",
          badge: "/icons/badge-96.png",
          data,
        },
      );
    }
    const older = worker({
      notifications: [
        {
          tag: "gelabber:u1:c1",
          data: { message: "m1", at: "2026-10-17T09:59:59Z" },
        },
      ],
    });
    await older.push(declarative(message));
    expect(older.showNotification).toHaveBeenCalledOnce();
    expect(older.showNotification.mock.calls[0][1].renotify).toBe(true);
  });

  it("replaces a recalled message on screen quietly, without its text", async () => {
    const recall = { ...message, body: "Nachricht gelöscht", recall: true };
    const w = worker({
      notifications: [
        {
          title: "Ada · #allgemein",
          body: "@Bob schau mal",
          tag: "gelabber:u1:c1",
          data: { message: "m2", at: message.at },
        },
      ],
    });
    await w.push(declarative(recall));
    expect(w.showNotification).toHaveBeenCalledExactlyOnceWith(
      "Ada · #allgemein",
      {
        body: "Nachricht gelöscht",
        tag: "gelabber:u1:c1",
        silent: true,
        icon: "/icons/icon-192.png",
        badge: "/icons/badge-96.png",
        data: {
          path: "/s/s1/c/c1",
          user: "u1",
          message: "m2",
          at: "2026-10-17T10:00:00.000002Z",
        },
      },
    );
  });

  it("brings nothing back that was swiped away, except where Safari needs it", async () => {
    const recall = { ...message, body: "Nachricht gelöscht", recall: true };
    // Chromium and Firefox put up with an occasional push that shows nothing.
    for (const endpoint of [
      "https://fcm.googleapis.com/fcm/send/x",
      "https://updates.push.services.mozilla.com/wpush/v2/x",
    ]) {
      const w = worker({ endpoint });
      await w.push(declarative(recall));
      expect(w.showNotification).not.toHaveBeenCalled();
    }
    // Safari ends the subscription after a few: a quiet notification, and
    // the same where the endpoint cannot be read.
    for (const endpoint of ["https://web.push.apple.com/x", undefined]) {
      const w = worker({ endpoint });
      await w.push(declarative(recall));
      expect(w.showNotification).toHaveBeenCalledOnce();
      expect(w.showNotification.mock.calls[0][1]).toMatchObject({
        body: "Nachricht gelöscht",
        silent: true,
      });
      expect(w.showNotification.mock.calls[0][1].renotify).toBeUndefined();
    }
  });

  it("leaves another message shown in the conversation as it is", async () => {
    const data = { message: "m3", at: "2026-10-17T10:00:00.000003Z" };
    const w = worker({
      notifications: [
        {
          title: "Ada · #allgemein",
          body: "neuer",
          tag: "gelabber:u1:c1",
          data,
        },
      ],
    });
    await w.push(
      declarative({ ...message, body: "Nachricht gelöscht", recall: true }),
    );
    expect(w.showNotification).toHaveBeenCalledExactlyOnceWith(
      "Ada · #allgemein",
      {
        body: "neuer",
        tag: "gelabber:u1:c1",
        silent: true,
        icon: "/icons/icon-192.png",
        badge: "/icons/badge-96.png",
        data,
      },
    );
  });

  it("ignores pushes that are not Gelabber messages", async () => {
    const w = worker();
    await w.push({ title: "x" });
    await w.push("not json");
    await w.push({ web_push: 8030, notification: { title: "x" } });
    await w.push(null, { title: "x", body: "", data: null });
    expect(w.showNotification).not.toHaveBeenCalled();
  });

  // What the server sends (backend/api/src/push, `Payload::encode`).
  const declared = {
    title: message.title,
    body: message.body,
    navigate: "https://chat.example.org/s/s1/c/c1",
    tag: "gelabber:u1:c1",
    lang: "de",
    renotify: true,
    silent: false,
    data: {
      path: message.path,
      user: message.user,
      channel: message.channel,
      message: message.message,
      at: message.at,
    },
  };
  const shownAsBefore = [
    "Ada · #allgemein",
    {
      body: "@Bob schau mal",
      tag: "gelabber:u1:c1",
      renotify: true,
      icon: "/icons/icon-192.png",
      badge: "/icons/badge-96.png",
      data: {
        path: "/s/s1/c/c1",
        user: "u1",
        channel: "c1",
        message: "m2",
        at: "2026-10-17T10:00:00.000002Z",
      },
    },
  ];

  it("reads a declarative push message where the browser hands over its JSON", async () => {
    const w = worker();
    await w.push({ web_push: 8030, notification: declared, mutable: true });
    expect(w.showNotification).toHaveBeenCalledWith(...shownAsBefore);
  });

  it("reads the notification a browser built from a declarative push message", async () => {
    const w = worker();
    await w.push(null, {
      title: declared.title,
      body: declared.body,
      tag: declared.tag,
      data: declared.data,
    });
    expect(w.showNotification).toHaveBeenCalledWith(...shownAsBefore);
  });
});

// GEL-239: a conversation read on another device leaves this screen, and a
// notification marks its conversation read without opening the app.
describe("PWA push: read elsewhere and mark as read", () => {
  const at = (n) => `2026-10-17T10:00:00.00000${n}Z`;
  const onScreen = (message, n, tag = "gelabber:u1:c1") => ({
    title: "Ada · #allgemein",
    body: message,
    tag,
    data: { path: "/s/s1/c/c1", user: "u1", message, at: at(n) },
  });
  // As the server sends it (`Recall::Read` in backend/api/src/push).
  const readUpTo = (message, n) => ({
    web_push: 8030,
    notification: {
      title: "Auf einem anderen Gerät gelesen",
      body: "",
      data: {
        path: "/s/s1/c/c1",
        user: "u1",
        channel: "c1",
        message,
        at: at(n),
        recall: true,
        read: true,
      },
    },
  });

  it("closes what was read up to the message, and shows nothing", async () => {
    for (const [message, n] of [
      ["m2", 2],
      ["m1", 1],
    ]) {
      const w = worker({ notifications: [onScreen(message, n)] });
      await w.push(readUpTo("m2", 2));
      expect(w.shown).toEqual([]);
      expect(w.showNotification).not.toHaveBeenCalled();
    }
  });

  it("leaves a newer message and other conversations on screen", async () => {
    const w = worker({
      notifications: [
        onScreen("m3", 3),
        onScreen("m1", 1, "gelabber:u1:c2"),
        onScreen("m1", 1, "gelabber:u2:c1"),
      ],
    });
    await w.push(readUpTo("m2", 2));
    expect(w.shown.map((n) => [n.tag, n.body])).toEqual([
      ["gelabber:u1:c1", "m3"],
      ["gelabber:u1:c2", "m1"],
      ["gelabber:u2:c1", "m1"],
    ]);
    expect(w.showNotification).not.toHaveBeenCalled();
  });

  const pushed = (data = {}) => ({
    web_push: 8030,
    notification: {
      title: "Ada",
      body: "hallo",
      data: {
        path: "/d/c1",
        user: "u1",
        channel: "c1",
        message: "m2",
        at: at(2),
        ...data,
      },
    },
  });

  it("offers to mark the conversation read in the words the push brought", async () => {
    const w = worker();
    await w.push(pushed({ read_action: "Als gelesen markieren" }));
    const [, options] = w.showNotification.mock.calls[0];
    expect(options.actions).toEqual([
      { action: "read", title: "Als gelesen markieren" },
    ]);
    expect(options.data).toMatchObject({ channel: "c1", message: "m2" });
    // Shown again in place of a newer push, it keeps its action.
    await w.push(pushed({ message: "m1", at: at(1) }));
    expect(w.showNotification.mock.calls[1][1].actions).toEqual(
      options.actions,
    );
  });

  it("offers no action where the push brought no words for it", async () => {
    const w = worker();
    await w.push(pushed());
    expect(w.showNotification.mock.calls[0][1].actions).toBeUndefined();
  });

  function api(w, session = { csrf_token: "token-1" }) {
    w.fetch.mockImplementation(async (path) =>
      path === "/api/auth/session"
        ? new Response(JSON.stringify(session), {
            status: session ? 200 : 401,
          })
        : new Response("{}", { status: 200 }),
    );
  }
  const data = {
    path: "/d/c1",
    user: "u1",
    channel: "c1",
    message: "m2",
    at: at(2),
  };

  it("marks the conversation read with the session, without opening the app", async () => {
    const running = appWindow("/d/other", { visibilityState: "visible" });
    const w = worker({ windows: [running] });
    api(w);
    const close = await w.tap(data, "read");
    expect(close).toHaveBeenCalledOnce();
    expect(w.fetch).toHaveBeenLastCalledWith("/api/channels/c1/read", {
      method: "PUT",
      credentials: "same-origin",
      headers: {
        "Content-Type": "application/json",
        "X-CSRF-Token": "token-1",
      },
      body: JSON.stringify({ message_id: "m2" }),
    });
    expect(w.openWindow).not.toHaveBeenCalled();
    expect(running.postMessage).not.toHaveBeenCalled();
    expect(running.focus).not.toHaveBeenCalled();
  });

  it("only closes the notification once the session has ended", async () => {
    const w = worker();
    api(w, null);
    const close = await w.tap(data, "read");
    expect(close).toHaveBeenCalledOnce();
    expect(w.fetch).toHaveBeenCalledExactlyOnceWith(
      "/api/auth/session",
      expect.anything(),
    );
    expect(w.openWindow).not.toHaveBeenCalled();
  });

  it("opens the conversation on a tap beside the action, as before", async () => {
    const w = worker();
    await w.tap(data);
    expect(w.openWindow).toHaveBeenCalledWith("/d/c1");
    expect(w.fetch).not.toHaveBeenCalled();
  });
});

// GEL-201: who wrote, as a picture, and how many messages came.
describe("PWA push: the author's picture and the count", () => {
  const AVATAR =
    "/api/avatars/0b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d/1b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d";
  // As the server sends a message's push (`Extras` in backend/api/src/push):
  // the picture's path and the words for the count, both in `data`.
  const pushed = (patch = {}) => ({
    web_push: 8030,
    notification: {
      title: "Ada · #allgemein · Runde",
      body: "@Bob schau mal",
      data: {
        path: "/s/s1/c/c1",
        user: "u1",
        channel: "c1",
        message: "m2",
        at: "2026-10-17T10:00:00.000002Z",
        more: "{count} neue Nachrichten",
        ...patch,
      },
    },
  });
  const image = (bytes = [1, 2, 255], type = "image/webp", status = 200) =>
    new Response(new Uint8Array(bytes), {
      status,
      headers: { "Content-Type": type },
    });
  const shownOptions = (w) => w.showNotification.mock.calls.at(-1)[1];

  it("shows the author's picture, loaded with the session", async () => {
    const w = worker();
    w.fetch.mockResolvedValue(image());
    await w.push(pushed({ icon: AVATAR }));
    expect(w.fetch).toHaveBeenCalledExactlyOnceWith(
      AVATAR,
      expect.objectContaining({ credentials: "same-origin" }),
    );
    expect(shownOptions(w).icon).toBe("data:image/webp;base64,AQL/");
  });

  it("keeps the app's icon where the picture cannot be had", async () => {
    for (const answer of [
      // Signed out on this device, not an image, far too large, offline.
      image([1], "application/json", 401),
      image([1], "text/html"),
      image(Array(256 * 1024 + 1).fill(0), "image/png"),
      new TypeError("offline"),
    ]) {
      const w = worker();
      if (answer instanceof Error) w.fetch.mockRejectedValue(answer);
      else w.fetch.mockResolvedValue(answer);
      await w.push(pushed({ icon: AVATAR }));
      expect(w.showNotification).toHaveBeenCalledOnce();
      expect(shownOptions(w).icon).toBe("/icons/icon-192.png");
    }
  });

  // GEL-514: a slow picture holds the notification back 400 ms at most.
  it("waits 400 ms for a slow picture, then shows the app's icon", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    try {
      const w = worker();
      w.fetch.mockReturnValue(new Promise(() => {}));
      const pushing = w.push(pushed({ icon: AVATAR }));
      await vi.advanceTimersByTimeAsync(399);
      expect(w.showNotification).not.toHaveBeenCalled();
      await vi.advanceTimersByTimeAsync(1);
      await pushing;
      expect(w.fetch).toHaveBeenCalledOnce();
      expect(shownOptions(w).icon).toBe("/icons/icon-192.png");
    } finally {
      vi.useRealTimers();
    }
  });

  it("loads nothing but an uploaded picture of this server", async () => {
    for (const icon of [
      "https://evil.example/a.png",
      "//evil.example/api/avatars/x/y",
      "/api/auth/logout",
      `${AVATAR}/../../auth/logout`,
      `${AVATAR}/animated`,
      `${AVATAR}?animated`,
      7,
      undefined,
    ]) {
      const w = worker();
      await w.push(pushed({ icon }));
      expect(w.fetch, String(icon)).not.toHaveBeenCalled();
      expect(shownOptions(w).icon).toBe("/icons/icon-192.png");
    }
  });

  // GEL-514: several messages of a channel may come from several people:
  // titled by place, the latest one's author before its text, the count
  // last.
  const channelMany = {
    many_title: "#allgemein · Runde",
    many_body: "Ada: @Bob schau mal",
  };

  it("ends with how many messages came once it replaces an older one", async () => {
    const w = worker();
    await w.push(
      pushed({
        message: "m1",
        at: "2026-10-17T10:00:00.000001Z",
        ...channelMany,
      }),
    );
    expect(w.showNotification.mock.calls.at(-1)[0]).toBe(
      "Ada · #allgemein · Runde",
    );
    expect(shownOptions(w)).toMatchObject({
      body: "@Bob schau mal",
      data: { message: "m1", count: 1 },
    });
    // The worker's list is what was shown: the next push counts on.
    const second = worker({
      notifications: [{ tag: "gelabber:u1:c1", ...shownOptions(w) }],
    });
    await second.push(pushed(channelMany));
    expect(second.showNotification.mock.calls.at(-1)[0]).toBe(
      "#allgemein · Runde",
    );
    expect(shownOptions(second)).toMatchObject({
      body: "Ada: @Bob schau mal\n2 neue Nachrichten",
      data: { message: "m2", count: 2 },
    });
  });

  it("keeps a direct message's title and puts the count after its text", async () => {
    const w = worker({
      notifications: [
        {
          title: "Ada",
          body: "hallo",
          tag: "gelabber:u1:d1",
          data: { message: "m1", at: "2026-10-17T09:59:59Z", count: 1 },
        },
      ],
    });
    await w.push({
      web_push: 8030,
      notification: {
        title: "Ada",
        body: "noch da?",
        data: {
          ...pushed().notification.data,
          path: "/d/d1",
          channel: "d1",
        },
      },
    });
    expect(w.showNotification.mock.calls.at(-1)[0]).toBe("Ada");
    expect(shownOptions(w).body).toBe("noch da?\n2 neue Nachrichten");
  });

  // GEL-514 (F14): with the content hidden the text stays empty, the title
  // says that several came. The push's words then hold no number.
  it("counts on from a page's notification, also with the content hidden", async () => {
    const w = worker({
      notifications: [
        {
          title: "Neue Nachrichten von Ada",
          body: "",
          tag: "gelabber:u1:c1",
          // What src/pwa/notifications.ts writes.
          data: { message: "m1", at: "2026-10-17T09:59:59Z", count: 2 },
        },
      ],
    });
    await w.push({
      web_push: 8030,
      notification: {
        ...pushed().notification,
        title: "New message from Ada",
        body: "",
        data: {
          ...pushed().notification.data,
          more: "",
          many: "New messages from Ada",
        },
      },
    });
    expect(w.showNotification.mock.calls.at(-1)[0]).toBe(
      "New messages from Ada",
    );
    expect(shownOptions(w)).toMatchObject({
      body: "",
      data: { count: 3 },
    });
  });

  it("counts nothing a push brought no words for, and nothing shown without a count", async () => {
    const earlier = {
      title: "Ada · Runde",
      body: "Ada ist live in Lounge.",
      tag: "gelabber:u1:c1",
      data: { message: "live", at: "2026-10-17T09:00:00Z" },
    };
    // A message over a Live notice, or over what a worker before the count
    // showed: the first that counts.
    const w = worker({ notifications: [earlier] });
    await w.push(pushed());
    expect(shownOptions(w).body).toBe("@Bob schau mal");
    expect(shownOptions(w).data.count).toBe(1);
    // A Live over two messages (backend/api/src/push/voice.rs sends no
    // `more`) says only itself.
    const live = worker({
      notifications: [{ ...earlier, data: { ...earlier.data, count: 2 } }],
    });
    await live.push(pushed({ more: undefined }));
    expect(shownOptions(live).body).toBe("@Bob schau mal");
    expect(shownOptions(live).data).not.toHaveProperty("count");
  });

  it("no longer counts a message that was deleted", async () => {
    const w = worker({
      notifications: [
        {
          title: "Ada · #allgemein · Runde",
          body: "3 neue Nachrichten\n@Bob schau mal",
          tag: "gelabber:u1:c1",
          icon: "data:image/webp;base64,AQL/",
          data: { message: "m2", at: "2026-10-17T10:00:00.000002Z", count: 3 },
        },
      ],
    });
    await w.push(
      pushed({ recall: true, more: undefined, body: "Nachricht gelöscht" }),
    );
    expect(shownOptions(w)).toMatchObject({
      silent: true,
      data: { message: "m2", count: 2 },
    });
  });

  it("no longer counts a deleted message under a newer one", async () => {
    const w = worker();
    await w.push(pushed());
    const newer = pushed({ message: "m3", at: "2026-10-17T10:00:00.000003Z" });
    await w.push(newer);
    const { data } = shownOptions(w);
    expect(data).toMatchObject({ message: "m3", count: 2 });

    const recalled = worker({
      notifications: [{ title: "Ada", body: "", tag: "gelabber:u1:c1", data }],
    });
    await recalled.push(
      pushed({ recall: true, more: undefined, body: "Nachricht gelöscht" }),
    );
    expect(shownOptions(recalled).data).toMatchObject({
      message: "m3",
      count: 1,
    });
  });

  it("shows a notification again with the picture it had", async () => {
    const w = worker({
      notifications: [
        {
          title: "Ada · #allgemein · Runde",
          body: "schon da",
          tag: "gelabber:u1:c1",
          icon: "data:image/webp;base64,AQL/",
          data: { message: "m2", at: "2026-10-17T10:00:00.000002Z", count: 1 },
        },
      ],
    });
    await w.push(pushed());
    expect(shownOptions(w)).toMatchObject({
      body: "schon da",
      silent: true,
      icon: "data:image/webp;base64,AQL/",
    });
  });
});

describe("PWA push subscription renewal", () => {
  const fresh = {
    toJSON: () => ({
      endpoint: "https://updates.push.services.mozilla.com/wpush/v2/new",
      keys: { p256dh: "p", auth: "a" },
    }),
  };
  function api(w, session = { csrf_token: "token-1" }) {
    w.fetch.mockImplementation(async (path) =>
      path === "/api/auth/session"
        ? new Response(JSON.stringify(session), {
            status: session ? 200 : 401,
          })
        : new Response(null, { status: 204 }),
    );
  }

  it("tells the server the subscription the browser put in place", async () => {
    const w = worker();
    api(w);
    await w.subscriptionChange({ newSubscription: fresh });
    expect(w.subscribe).not.toHaveBeenCalled();
    expect(w.fetch).toHaveBeenLastCalledWith("/api/push/subscriptions", {
      method: "POST",
      credentials: "same-origin",
      headers: {
        "Content-Type": "application/json",
        "X-CSRF-Token": "token-1",
      },
      body: JSON.stringify(fresh.toJSON()),
    });
  });

  // GEL-797: the server gives a new subscription without a choice every push.
  it("keeps the device's push choice", async () => {
    const pushChoice = { enabled: false, kinds: ["dm"] };
    const w = worker({ pushChoice });
    api(w);
    await w.subscriptionChange({ newSubscription: fresh });
    const [, { body }] = w.fetch.mock.calls.at(-1);
    expect(JSON.parse(body)).toEqual({ ...fresh.toJSON(), ...pushChoice });
  });

  it("subscribes again with the old key where the browser only dropped it", async () => {
    const w = worker();
    api(w);
    const key = new Uint8Array([1, 2, 3]).buffer;
    w.subscribe.mockResolvedValue(fresh);
    await w.subscriptionChange({
      newSubscription: null,
      oldSubscription: { options: { applicationServerKey: key } },
    });
    expect(w.subscribe).toHaveBeenCalledWith({
      userVisibleOnly: true,
      applicationServerKey: key,
    });
    expect(w.fetch).toHaveBeenLastCalledWith(
      "/api/push/subscriptions",
      expect.objectContaining({ method: "POST" }),
    );
  });

  it("leaves it to the next start without a session or a key", async () => {
    const signedOut = worker();
    api(signedOut, null);
    await signedOut.subscriptionChange({ newSubscription: fresh });
    expect(signedOut.fetch).toHaveBeenCalledTimes(1);

    const keyless = worker();
    api(keyless);
    await keyless.subscriptionChange({ newSubscription: null });
    expect(keyless.subscribe).not.toHaveBeenCalled();
    expect(keyless.fetch).not.toHaveBeenCalled();

    const refused = worker();
    api(refused);
    refused.subscribe.mockRejectedValue(new Error("denied"));
    await refused.subscriptionChange({
      oldSubscription: {
        options: { applicationServerKey: new ArrayBuffer(1) },
      },
    });
    expect(refused.fetch).not.toHaveBeenCalled();
  });
});
