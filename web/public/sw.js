/* Only a public offline page is cached. App assets and authenticated data
   stay on the network, so deployment updates never mix cached app versions. */
/* global self, caches, fetch, URL, Request, Response, AbortSignal, btoa, setTimeout,
   indexedDB */
const CACHE_PREFIX = "gelabber-pwa-offline-";
// Raise with every change to offline.html: nothing else replaces the cached
// copy. src/pwa/worker.test.mjs fails when the page changes without it.
const CACHE_NAME = `${CACHE_PREFIX}v7`;
const OFFLINE_URL = "/offline.html";
// Pages of the app itself. API, gateway/media traffic, attachment downloads
// and static files never match.
const APP_PAGE =
  /^(?:\/(?:login|register|forgot-password|reset-password|verify-email|confirm-email|profile|sign-in\/(?:name|code)|passkey-sign-in|discover|join-requests|share)\/?|\/(?:s|d|invite|template|friend|settings|operator|betrieb)(?:\/.*)?|\/)$/;

self.addEventListener("install", (event) => {
  event.waitUntil(
    caches
      .open(CACHE_NAME)
      .then((cache) =>
        cache.add(new Request(OFFLINE_URL, { cache: "reload" })),
      ),
  );
  // Updates wait for existing tabs to close. Never reload an active call.
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches.keys().then(async (names) => {
      await Promise.all(
        names
          .filter(
            (name) => name.startsWith(CACHE_PREFIX) && name !== CACHE_NAME,
          )
          .map((name) => caches.delete(name)),
      );
      await self.clients.claim();
    }),
  );
});

// What another app shares to the installed app (GEL-348, `share_target` in
// the manifest) waits on the device until the page at /share reads it.
// Database, version, store, key and fields as in src/share/store.ts.
const SHARE_PAGE = "/share";

function inShareStore(work) {
  return new Promise((resolve, reject) => {
    const opening = indexedDB.open("gelabber-share", 1);
    opening.onupgradeneeded = () => opening.result.createObjectStore("shares");
    opening.onerror = () => reject(opening.error);
    opening.onsuccess = () => {
      const db = opening.result;
      try {
        const transaction = db.transaction("shares", "readwrite");
        transaction.oncomplete = () => resolve();
        transaction.onabort = () => reject(transaction.error);
        work(transaction.objectStore("shares"));
      } catch (error) {
        reject(error);
      }
      // Once the transaction is through.
      db.close();
    };
  });
}

// One share at a time. The one before goes first, on its own: it neither
// takes the room nor comes back when this one cannot be stored.
async function keepShare(request) {
  await inShareStore((shares) => shares.clear());
  const form = await request.formData();
  const text = (name) => {
    const value = form.get(name);
    return typeof value === "string" ? value : "";
  };
  const share = {
    at: Date.now(),
    text: text("text"),
    url: text("url"),
    files: form.getAll("files").filter((file) => typeof file !== "string"),
  };
  await inShareStore((shares) => shares.put(share, "waiting"));
}

// How long a page may take to answer before the offline page shows (GEL-1059).
// Twice what a new connection took at a round trip of 3 s (7.3 s).
const PAGE_WAIT_MS = 15_000;

/** The page from the network, else the offline page. */
async function appPage(event) {
  const answer = await Promise.race([
    fetch(event.request).catch(() => "failed"),
    new Promise((resolve) => setTimeout(resolve, PAGE_WAIT_MS, "silent")),
  ]);
  if (typeof answer !== "string") return answer;
  if (answer === "silent")
    event.waitUntil(
      reloadOnceAnswered(event.resultingClientId).catch(() => {}),
    );
  const cache = await caches.open(CACHE_NAME);
  return (await cache.match(OFFLINE_URL)) ?? Response.error();
}

/** Has the offline page load its address again once the server answers. That
 * takes a request of its own: Chromium cancels the page's when the offline
 * page takes its place. */
async function reloadOnceAnswered(clientId) {
  await fetch(OFFLINE_URL, { method: "HEAD", cache: "no-store" });
  const page = await self.clients.get(clientId);
  page?.postMessage({ type: "gelabber:answered" });
}

self.addEventListener("fetch", (event) => {
  const request = event.request;
  const url = new URL(request.url);
  if (
    request.method === "POST" &&
    request.mode === "navigate" &&
    url.origin === self.location.origin &&
    url.pathname === SHARE_PAGE
  ) {
    const goTo = (path) => Response.redirect(new URL(path, url).href, 303);
    event.respondWith(
      keepShare(request).then(
        () => goTo(SHARE_PAGE),
        () => goTo(`${SHARE_PAGE}?failed=true`),
      ),
    );
    return;
  }
  // Only real app-page navigations receive an offline fallback. In particular,
  // API, gateway/media traffic and attachment downloads are never intercepted.
  if (
    request.method !== "GET" ||
    request.mode !== "navigate" ||
    url.origin !== self.location.origin ||
    !APP_PAGE.test(url.pathname)
  ) {
    return;
  }
  event.respondWith(appPage(event));
});

// Message notifications are shown through this worker's registration
// (src/pwa/notifications.ts), because phones do not let a page create one
// itself. While the app is closed, messages arrive here as Web Push
// (src/pwa/push.ts, backend/api/src/push).
// A voice channel's page with its chat open (GEL-511), or answering a ring
// into the call (GEL-202): the fragments a tap keeps (`VOICE_CHAT_FRAGMENT`
// and `RING_FRAGMENT` in src/messages/notify.ts).
const SERVER_CHANNEL = /^\/s\/[^/]+\/c\/[^/]+$/;
const FRAGMENTS = ["#chat", "#ring"];
// A direct message or a group whose call rings (GEL-322).
const CALLED = /^\/d\/[^/]+#ring$/;
// New join requests lead to their queue in the server's settings (GEL-146;
// `JOIN_REQUESTS_FRAGMENT` in src/messages/notify.ts).
const JOIN_REQUESTS =
  /^\/s\/[^/]+\/settings#server-settings-beitrittsanfragen$/;
// The one parameter it keeps: the message a reminder leads to (GEL-120).
const CONVERSATION = /^\/(?:d\/[^/]+|s\/[^/]+\/c\/[^/]+)$/;
const MESSAGE = /^[\w-]+$/;
function notificationTarget(data) {
  try {
    const url = new URL(data.path, self.location.origin);
    if (url.origin === self.location.origin && APP_PAGE.test(url.pathname)) {
      const message = url.searchParams.get("m") ?? "";
      const at =
        CONVERSATION.test(url.pathname) && MESSAGE.test(message)
          ? `?m=${message}`
          : "";
      const fragment =
        (FRAGMENTS.includes(url.hash) && SERVER_CHANNEL.test(url.pathname)) ||
        CALLED.test(url.pathname + url.hash) ||
        JOIN_REQUESTS.test(url.pathname + url.hash)
          ? url.hash
          : "";
      return url.pathname + at + fragment;
    }
  } catch {
    // No usable address on the notification.
  }
  return "/";
}

// The session's token for a change the worker makes on its own, as the app
// would (`X-CSRF-Token`); none when the session has ended.
async function csrfToken() {
  const session = await fetch("/api/auth/session", {
    credentials: "same-origin",
    cache: "no-store",
  });
  if (!session.ok) return null;
  const { csrf_token: token } = await session.json();
  return typeof token === "string" ? token : null;
}

// The action of a message's notification that marks its conversation read.
const READ_ACTION = "read";

// "Als gelesen markieren" on a message's notification (GEL-239): the
// conversation is read up to the message it stands for, with the device's
// session and no window. The server then withdraws the notification on the
// account's other devices. Signed out, offline or with the message gone,
// nothing changes but the notification closing.
async function markRead(data) {
  if (typeof data.channel !== "string" || typeof data.message !== "string")
    return;
  const token = await csrfToken();
  if (!token) return;
  await fetch(`/api/channels/${encodeURIComponent(data.channel)}/read`, {
    method: "PUT",
    credentials: "same-origin",
    headers: {
      "Content-Type": "application/json",
      "X-CSRF-Token": token,
    },
    body: JSON.stringify({ message_id: data.message }),
  });
}

self.addEventListener("notificationclick", (event) => {
  const data = event.notification.data ?? {};
  event.notification.close();
  if (event.action === READ_ACTION) {
    event.waitUntil(markRead(data).catch(() => {}));
    return;
  }
  const path = notificationTarget(data);
  event.waitUntil(
    self.clients
      .matchAll({ type: "window", includeUncontrolled: true })
      .then(async (clients) => {
        // A tab showing an attachment shares the origin but is not the app.
        const windows = clients.filter((client) =>
          APP_PAGE.test(new URL(client.url).pathname),
        );
        const open =
          windows.find((client) => client.focused) ??
          windows.find((client) => client.visibilityState === "visible") ??
          windows[0];
        if (!open) {
          await self.clients.openWindow(path);
          return;
        }
        // The running app changes route itself. Navigating its window from
        // here would reload the page and end a call.
        open.postMessage({
          type: "gelabber:open-conversation",
          path,
          user: data.user,
        });
        await open.focus().catch(() => {});
      }),
  );
});

// The same order as `chronological` in src/messages/pages.ts, enough for two
// RFC 3339 times of the server: the time, then the id.
function notOlder(shown, message, at) {
  if (shown.message === message) return true;
  if (typeof shown.at !== "string") return false;
  const a = Date.parse(shown.at);
  const b = Date.parse(at);
  if (a !== b) return a > b;
  return shown.at === at ? shown.message > message : shown.at > at;
}

// The lock the windows take while they show or close the account's
// notifications (`alone` in src/pwa/notifications.ts).
function alone(user, change) {
  const locks = self.navigator && self.navigator.locks;
  if (!locks) return change();
  return locks
    .request(`gelabber:notifications:${user}`, change)
    .catch(() => change());
}

const APP_ICON = "/icons/icon-192.png";
// The app's mark where the system shows a small monochrome one beside the
// picture (Android's status bar; GEL-514). As `BADGE` in
// src/pwa/notifications.ts.
const BADGE = "/icons/badge-96.png";
// An uploaded picture, of an account or of a member in one server (GEL-94,
// backend/api/src/avatars.rs and servers/member_profile.rs), nothing else of
// the API.
// An animated one (GEL-330) has the same address, which serves its first
// frame.
const AVATAR =
  /^\/api\/(?:avatars|server-avatars\/[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12})\/[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}\/[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i;
// As `ICON_MAX_BYTES`, `ICON_LOAD_MS` and `ICON_WAIT_MS` in
// src/pwa/notifications.ts.
const ICON_MAX_BYTES = 256 * 1024;
const ICON_LOAD_MS = 2000;
// The notification waits this long for its picture, then shows with the
// app's icon (GEL-514). The load goes on while the worker lives, so a slow
// picture usually lands in the browser's cache for the next notification.
const ICON_WAIT_MS = 400;

// The icon of a message's notification: its author's picture (`data.icon`
// of the push, GEL-201), else the app's. Pictures need the session, and a
// browser loads a notification's icon in its own way, not reliably with
// the cookie: the worker loads it and hands the notification a `data:` URL.
// Signed out, offline, too slow or too large, the app's icon shows.
async function iconOf(path) {
  if (typeof path !== "string" || !AVATAR.test(path)) return APP_ICON;
  try {
    const response = await fetch(path, {
      credentials: "same-origin",
      signal: AbortSignal.timeout(ICON_LOAD_MS),
    });
    if (!response.ok) return APP_ICON;
    const type = (response.headers.get("Content-Type") || "")
      .split(";")[0]
      .trim()
      .toLowerCase();
    if (!/^image\/(?:png|jpeg|webp)$/.test(type)) return APP_ICON;
    const bytes = new Uint8Array(await response.arrayBuffer());
    if (bytes.length === 0 || bytes.length > ICON_MAX_BYTES) return APP_ICON;
    let binary = "";
    for (let at = 0; at < bytes.length; at += 0x8000) {
      binary += String.fromCharCode.apply(
        null,
        bytes.subarray(at, at + 0x8000),
      );
    }
    return `data:${type};base64,${btoa(binary)}`;
  } catch {
    return APP_ICON;
  }
}

// The picture, or the app's icon once the notification waited long enough.
function iconSoon(path) {
  return Promise.race([
    iconOf(path),
    new Promise((resolve) => setTimeout(() => resolve(APP_ICON), ICON_WAIT_MS)),
  ]);
}

// How many messages the notifications on screen under a tag stand for
// (`data.count`, also what the pages write: `standing` in
// src/pwa/notifications.ts). One without a count stands for none: a Live
// notice, or what a worker or page before v0.16 showed.
function standing(shown) {
  let count = 0;
  for (const one of shown) {
    const n = one.data && one.data.count;
    if (typeof n === "number" && n > count) count = n;
  }
  return count;
}

// The text of a notification that stands for `count` messages: from the
// second on the message first (`data.many_body` where the push brings one,
// "Ada: Hallo" under a channel's place) and how many last, in the words the
// push brought (`data.more`, "{count} neue Nachrichten"; `countedBody` on
// the pages; GEL-514). Words without a number say no count: the content is
// hidden, and so is the text.
function counted(data, count) {
  if (count < 2) return data.body;
  const body = typeof data.many_body === "string" ? data.many_body : data.body;
  const more = data.more;
  if (typeof more !== "string" || !more.includes("{count}")) return body;
  const tail = more.replace("{count}", String(count));
  return body ? `${body}\n${tail}` : tail;
}

// Every message push shows a notification: a browser takes one that shows
// nothing as a silent push and may end the subscription (`userVisibleOnly`). That holds
// with a window open too, since the server pushes only when no window is in
// use. A window may announce the same message; the tag and the lock keep it
// to one.
async function showPushed(data) {
  const tag = `gelabber:${data.user}:${data.channel}`;
  // Loaded before the windows are made to wait.
  const icon = await iconSoon(data.icon);
  await alone(data.user, async () => {
    const shown = await self.registration.getNotifications({ tag });
    // A window may have shown it already, or a newer one: show that again,
    // quietly, in its place.
    const current = shown.find(
      (n) => n.data && notOlder(n.data, data.message, data.at),
    );
    if (current) {
      await self.registration.showNotification(current.title, {
        body: current.body,
        tag,
        silent: true,
        icon: current.icon || APP_ICON,
        badge: BADGE,
        actions: current.actions,
        data: current.data,
      });
      return;
    }
    // Only a message's push brings the words for a count; a Live or a call
    // counts nothing.
    const count = typeof data.more === "string" ? standing(shown) + 1 : 0;
    const told = {
      path: data.path,
      user: data.user,
      channel: data.channel,
      message: data.message,
      at: data.at,
    };
    if (count) told.count = count;
    // A message's push names its action (GEL-239); a browser that shows
    // none ignores it.
    const actions =
      typeof data.read_action === "string"
        ? [{ action: READ_ACTION, title: data.read_action }]
        : undefined;
    // From the second on the push's title for several: a channel's place
    // (`data.many_title`), or with the content hidden the plural one
    // (`data.many`).
    const many =
      typeof data.many_title === "string" ? data.many_title : data.many;
    const title = count >= 2 && typeof many === "string" ? many : data.title;
    await self.registration.showNotification(title, {
      body: counted(data, count),
      tag,
      renotify: true,
      icon,
      badge: BADGE,
      actions,
      data: told,
    });
  });
}

// Safari ends a subscription after a few pushes that showed nothing.
// Chromium and Firefox allow an occasional one: Chromium from a budget the
// use of the app earns, Firefox from a quota that visits refill.
async function strictAboutSilentPushes() {
  try {
    const subscription = await self.registration.pushManager?.getSubscription();
    const host = new URL(subscription.endpoint).hostname;
    return host === "push.apple.com" || host.endsWith(".push.apple.com");
  } catch {
    return true;
  }
}

// A deleted message (`recall` from backend/api/src/push): what is on screen for it
// becomes "Nachricht gelöscht", quietly. A newer message shown in its place
// stays. With nothing shown (the push service replaced the queued message
// by this one, or it was swiped away) nothing comes back, except where a
// push that shows nothing costs the subscription (Safari).
async function showRecalled(data) {
  const tag = `gelabber:${data.user}:${data.channel}`;
  await alone(data.user, async () => {
    const shown = await self.registration.getNotifications({ tag });
    const other = shown.find((n) => n.data && n.data.message !== data.message);
    if (
      !other &&
      !shown.some((n) => n.data && n.data.message === data.message) &&
      !(await strictAboutSilentPushes())
    )
      return;
    const current = other ?? { title: data.title, body: data.body };
    // The deleted message no longer counts among those the next
    // notification of the conversation stands for. A newer one on screen
    // still counts itself.
    const left = standing(shown) - 1;
    const kept = other && { ...other.data };
    if (kept && typeof kept.count === "number") kept.count = Math.max(1, left);
    const told = {
      path: data.path,
      user: data.user,
      message: data.message,
      at: data.at,
    };
    if (left > 0) told.count = left;
    await self.registration.showNotification(current.title, {
      body: current.body,
      tag,
      silent: true,
      icon: current.icon || APP_ICON,
      badge: BADGE,
      actions: current.actions,
      data: kept ?? told,
    });
  });
}

// The conversation was read on another device (`recall` with `read` from
// backend/api/src/push, GEL-239): what is on screen for it up to the read
// message closes. A newer message shown in its place stays. The server
// sends none of these to Safari, which would end the subscription over a
// push that shows nothing.
async function closeRead(data) {
  const tag = `gelabber:${data.user}:${data.channel}`;
  await alone(data.user, async () => {
    for (const shown of await self.registration.getNotifications({ tag })) {
      const newer =
        shown.data &&
        shown.data.message !== data.message &&
        notOlder(shown.data, data.message, data.at);
      if (!newer) shown.close();
    }
  });
}

// What a push is about, in the fields the page puts on its own
// notifications. The server sends a declarative push message
// (backend/api/src/push, `Payload::encode`):
// - A browser that knows them (Safari from iOS 18.4) hands over the
//   notification it would show, with these fields as its data.
// - Every other browser hands over the JSON, with them under
//   `notification`.
// Servers send only that form since v0.12, and an upgrade comes from the
// release before, so no push of an older form is still queued (GEL-446).
function pushed(event) {
  const proposed = event.notification;
  if (proposed && proposed.data && typeof proposed.data === "object") {
    return { ...proposed.data, title: proposed.title, body: proposed.body };
  }
  let json = null;
  try {
    json = event.data ? event.data.json() : null;
  } catch {
    // Not from Gelabber's server.
  }
  if (!json || typeof json !== "object") return null;
  const declared = json.web_push === 8030 ? json.notification : null;
  if (declared && declared.data && typeof declared.data === "object") {
    return { ...declared.data, title: declared.title, body: declared.body };
  }
  return null;
}

self.addEventListener("push", (event) => {
  const data = pushed(event);
  if (
    !data ||
    typeof data.title !== "string" ||
    typeof data.body !== "string" ||
    typeof data.user !== "string" ||
    typeof data.channel !== "string" ||
    typeof data.message !== "string" ||
    typeof data.at !== "string"
  )
    return;
  event.waitUntil(
    data.recall !== true
      ? showPushed(data)
      : data.read === true
        ? closeRead(data)
        : showRecalled(data),
  );
});

// Whether this device wants push and of which kinds, as the app left it
// (`keepChoice` in src/pwa/push.ts); nothing where it has not yet.
async function pushChoice() {
  try {
    const cache = await caches.open("gelabber-push-choice");
    const kept = await cache.match("/push-choice");
    if (!kept) return {};
    const { enabled, kinds } = await kept.json();
    return { enabled, kinds };
  } catch {
    return {};
  }
}

// The browser replaced this device's push subscription, or let it run out
// (Firefox does so; Chromium and Safari rarely or never tell). Without this
// the server would keep pushing to the old one until the app is opened
// again (`syncPush` in src/pwa/push.ts). The device's choice goes along:
// the server gives a new subscription without one every push. A session
// that has ended in the meantime answers 401 and nothing changes.
async function renewSubscription(event) {
  let fresh = event.newSubscription ?? null;
  if (!fresh) {
    const key = event.oldSubscription?.options?.applicationServerKey;
    if (!key) return;
    fresh = await self.registration.pushManager.subscribe({
      userVisibleOnly: true,
      applicationServerKey: key,
    });
  }
  const token = await csrfToken();
  if (!token) return;
  const { endpoint, keys } = fresh.toJSON();
  await fetch("/api/push/subscriptions", {
    method: "POST",
    credentials: "same-origin",
    headers: { "Content-Type": "application/json", "X-CSRF-Token": token },
    body: JSON.stringify({ endpoint, keys, ...(await pushChoice()) }),
  });
}

self.addEventListener("pushsubscriptionchange", (event) => {
  event.waitUntil(
    renewSubscription(event).catch(() => {
      // The app subscribes again on its next start.
    }),
  );
});
