// System notifications for messages. Phones do not let a page create one
// itself (`new Notification()` throws there), so with an active service worker
// the notification goes through its registration and public/sw.js handles the
// tap. Where no worker runs (vite dev, plain HTTP) the page shows it directly,
// as it always did. Either way this only works while the page is alive;
// delivery to a closed app would need Web Push.
import { isStoredAvatar } from "../auth/avatarUrl.ts";
import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { isConversationPath } from "../messages/notify.ts";
import { chronological } from "../messages/pages.ts";
import { useInstallation } from "./install.ts";
import { activeServiceWorker } from "./register.ts";

/** Posted by sw.js to the window it brought forward after a tap. */
export const NOTIFICATION_OPEN = "gelabber:open-conversation";

export type MessageNotification = {
  title: string;
  body: string;
  /** The title once it stands for several messages, where `title` names a
   * single one: a channel's place, or with the content hidden "Neue
   * Nachrichten von Ada" (`NotificationText` in
   * messages/notificationPrivacy.ts). */
  titleMany?: string;
  /** The text then, before the count that ends it. */
  bodyMany?: string;
  /** The count is not said (the content is hidden). */
  noCount?: boolean;
  /** Conversation it is about. A newer one replaces the older. */
  channelId: string;
  /** The message itself. Every window hears it; only one may announce it. */
  messageId: string;
  /** When it was created, as the server says: with the id its order. */
  createdAt: string;
  /** Where a tap leads; see `conversationPath` in messages/notify.ts. */
  path: string;
  /** Account it is shown for. A tap after an account change goes nowhere. */
  user: string;
  /** The author's uploaded picture, a path of this server: the icon, where
   * the platform shows one. */
  icon?: string | null;
  /** A chat message: when it replaces an older notification of its
   * conversation, its text starts with how many came. A Live notice counts
   * nothing. */
  counted?: boolean;
  /** Messages of the conversation that came since its last notification
   * and were not shown, as too close to it
   * (`createNotificationPacing`): they count too. */
  missed?: number;
};

type PageNotification = {
  onclick: (() => void) | null;
  onclose?: (() => void) | null;
  close: () => void;
};
type Options = {
  body: string;
  silent: boolean;
  tag: string;
  renotify: boolean;
  icon?: string;
  badge?: string;
  data?: {
    path: string;
    user: string;
    message: string;
    at: string;
    /** How many messages this notification stands for; public/sw.js counts
     * on from it, and this page from the worker's. */
    count?: number;
  };
};
type NotificationApi = {
  permission: string;
  new (title: string, options: Options): PageNotification;
};
// The part of ServiceWorkerRegistration used here, with the options above
// (lib.dom no longer lists `renotify`).
type Registration = {
  showNotification(title: string, options: Options): Promise<void>;
  getNotifications(filter?: {
    tag: string;
  }): Promise<{ tag: string; data?: unknown; close(): void }[]>;
};

// One notification per account and conversation. Without a conversation this
// is what all tags of the account start with.
const tagOf = (user: string, channelId = "") => `gelabber:${user}:${channelId}`;
// What this page showed itself, with how many messages each stands for.
const shownByPage = new Map<
  string,
  { notification: PageNotification; count: number; message: string }
>();

export const APP_ICON = "/icons/icon-192.png";
// The app's mark where the system shows a small monochrome one beside the
// picture (Android's status bar; GEL-514). As `BADGE` in public/sw.js.
const BADGE = "/icons/badge-96.png";
// The web client uploads 256×256 pictures of a few kilobytes. A larger one
// would sit in the browser's notification store as text: the app's icon
// instead.
const ICON_MAX_BYTES = 256 * 1024;
// A picture's load ends after this long.
const ICON_LOAD_MS = 2_000;
// A notification waits this long for its picture, then shows with the app's
// icon (GEL-514). The load goes on: a slow picture lands in the browser's
// cache for the next notification.
const ICON_WAIT_MS = 400;

/**
 * The author's picture as a `data:` URL for a notification's icon. Pictures
 * need the session (`/api/avatars`), and a browser loads a notification's
 * icon in its own way, not reliably with the cookie: the page loads it
 * itself, as public/sw.js does for a push (`iconOf`). Only an uploaded
 * picture: a link to another host is left alone. `undefined` where there is
 * none to show.
 */
export async function notificationIcon(
  path: string | null | undefined,
): Promise<string | undefined> {
  return path && isStoredAvatar(path) ? pictureData(path) : undefined;
}

/** A small picture this server stores, at `path`, as a `data:` URL;
 * `undefined` where it cannot be loaded. */
export async function pictureData(path: string): Promise<string | undefined> {
  try {
    const response = await fetch(path, {
      credentials: "same-origin",
      signal: AbortSignal.timeout(ICON_LOAD_MS),
    });
    if (!response.ok) return undefined;
    const type = (response.headers.get("Content-Type") ?? "")
      .split(";")[0]
      .trim()
      .toLowerCase();
    if (!/^image\/(?:png|jpeg|webp)$/.test(type)) return undefined;
    const bytes = new Uint8Array(await response.arrayBuffer());
    if (bytes.length === 0 || bytes.length > ICON_MAX_BYTES) return undefined;
    let binary = "";
    for (let at = 0; at < bytes.length; at += 0x8000)
      binary += String.fromCharCode(...bytes.subarray(at, at + 0x8000));
    return `data:${type};base64,${btoa(binary)}`;
  } catch {
    // Signed out, offline or too slow: the caller goes on without it.
    return undefined;
  }
}

/** How many messages a notification stands for that replaces one standing
 * for `standing`: those, the ones that came too fast after it to be shown
 * (`missed`), and its own. With nothing standing (read, or dismissed) the
 * count starts again. */
function countOn(standing: number, missed = 0): number {
  return standing > 0 ? standing + missed + 1 : 1;
}

/** The text of a notification that stands for `count` messages: from the
 * second on the message first and how many last, as the worker's (`counted`
 * in public/sw.js with the server's words; GEL-514). */
export function countedBody(
  message: Pick<MessageNotification, "body" | "bodyMany" | "noCount">,
  count: number,
): string {
  if (count < 2) return message.body;
  const body = message.bodyMany ?? message.body;
  if (message.noCount) return body;
  const tail = translate(chat, "notify.newCount", { count });
  return body ? `${body}\n${tail}` : tail;
}

/** The title of a notification that stands for `count` messages. */
function titleFor(message: MessageNotification, count: number): string {
  return count >= 2 && message.titleMany ? message.titleMany : message.title;
}

// Every window of the app hears the same messages, and each decides from its
// own visibility. Two Web Locks keep the windows of one account in step; the
// lock manager is shared by all windows of the origin and lets go of the locks
// of a window that closes or crashes.
//  - A visible window holds the first one, shared, for the conversation it
//    shows. A window in the background that finds it held shows nothing.
//  - The second is held, alone, for the moment a window shows, lists or
//    closes notifications of the account. A window coming back on screen
//    therefore closes what another one was about to show, instead of missing
//    it. And Chromium loses a notification that one window shows while
//    another one lists them: it is gone from every later list.
const viewingLock = (user: string, channelId: string) =>
  `gelabber:viewing:${user}:${channelId}`;
const changeLock = (user: string) => `gelabber:notifications:${user}`;
const lockManager = (): LockManager | undefined =>
  typeof navigator === "undefined" ? undefined : navigator.locks;
// Viewing locks this window has let go of. The lock manager may still list
// them for a moment.
let letGo: Promise<unknown> = Promise.resolve();
// How long one change may keep the other windows waiting. A browser call that
// never answers must not stop every window's notifications for good.
const CHANGE_HOLD_MS = 5_000;

const cueLock = (user: string) => `gelabber:cue:${user}`;
/** One message cue per account in this time, whichever window plays it. */
export const CUE_GAP_MS = 5_000;

/**
 * Play the message cue, unless a window of the account played it within
 * [`CUE_GAP_MS`]. Every window hears the same message, and two may want its
 * cue: one in front with the popup of a direct message, one in the
 * background that showed the notification (GEL-201). The window that gets
 * the lock plays and keeps it for the gap; the others find it taken.
 * Without a lock manager each window plays for itself, as before.
 * The result says whether this window played, once that is decided.
 */
export function oneCue(user: string, play: () => void): Promise<boolean> {
  const locks = lockManager();
  if (!locks) {
    play();
    return Promise.resolve(true);
  }
  return new Promise((resolve) => {
    let decided = false;
    const decide = (mine: boolean) => {
      if (decided) return;
      decided = true;
      if (mine) play();
      resolve(mine);
    };
    locks
      .request(cueLock(user), { ifAvailable: true }, (lock) => {
        decide(lock !== null);
        if (!lock) return undefined;
        return new Promise<void>((over) => setTimeout(over, CUE_GAP_MS));
      })
      // The lock manager refused (blocked storage, for one): rather a cue
      // too many than none.
      .catch(() => decide(true));
  });
}

/** Run `change` while no other window shows or closes this account's notifications. */
async function alone<T>(user: string, change: () => Promise<T>): Promise<T> {
  const locks = lockManager();
  if (!locks) return change();
  let changing: Promise<T> | undefined;
  try {
    await locks.request(changeLock(user), () => {
      const work = (changing = change());
      return new Promise<void>((through) => {
        const limit = setTimeout(through, CHANGE_HOLD_MS);
        const done = () => {
          clearTimeout(limit);
          through();
        };
        work.then(done, done);
      });
    });
  } catch {
    // The lock manager refused (blocked storage, for one). That must not
    // cost the notification.
  }
  return changing ?? change();
}

/** Whether a visible window of the app shows this conversation right now. */
async function onScreen(user: string, channelId: string): Promise<boolean> {
  const locks = lockManager();
  if (!locks) return false;
  try {
    await letGo;
    const name = viewingLock(user, channelId);
    const { held = [] } = await locks.query();
    return held.some((lock) => lock.name === name);
  } catch {
    return false;
  }
}

/** What is on screen for a conversation already.
 *
 * `announced`: a window of the app has already put this message, or a newer
 * one of its conversation, on screen. A window that catches up after a
 * reconnect hears older messages late; announcing one of those would sound
 * again and put it over the newer one. Notifications of clients before this
 * order was kept name only their message.
 *
 * `count`: how many messages the notification there stands for, which the
 * next one counts on from. One that says no count (a Live notice, or one a
 * client before v0.16 showed) stands for none. */
async function standing(
  registration: Registration,
  tag: string,
  message: Pick<MessageNotification, "messageId" | "createdAt">,
): Promise<{ announced: boolean; count: number }> {
  const mine = { id: message.messageId, created_at: message.createdAt };
  const found = { announced: false, count: 0 };
  try {
    for (const shown of await registration.getNotifications({ tag })) {
      const data = shown.data as
        { message?: unknown; at?: unknown; count?: unknown } | null | undefined;
      if (typeof data?.count === "number" && data.count > found.count)
        found.count = data.count;
      if (typeof data?.message !== "string") continue;
      if (
        data.message === message.messageId ||
        (typeof data.at === "string" &&
          chronological({ id: data.message, created_at: data.at }, mine) >= 0)
      )
        found.announced = true;
    }
  } catch {
    // Nothing known of what is shown: announce it, and count from here.
  }
  return found;
}

/**
 * Show one notification, unless a visible window of the app shows that
 * conversation or another window has already shown this message. Apart from
 * that the caller has decided that it is wanted; permission is only ever
 * requested from a button, never from here.
 * `onClick` runs for a notification the page showed. A tap on one the
 * worker showed arrives through `followNotificationTaps`.
 * The result names who showed it: the worker, the page,
 * nobody because the conversation is `viewed` in a visible window, or nobody
 * for another reason.
 *
 * On a phone the notification is all there is to notice a message by: it
 * sounds and vibrates as the device is set, and again for each later message
 * of the conversation (the caller spaces those out). On a desktop it stays
 * silent, as it always was.
 */
export async function showMessageNotification(
  message: MessageNotification,
  onClick: () => void,
): Promise<"worker" | "page" | "viewed" | "none"> {
  const api = (globalThis as { Notification?: NotificationApi }).Notification;
  if (!api || api.permission !== "granted") return "none";
  // Loaded while the windows agree on who shows it, not while they wait;
  // without it after ICON_WAIT_MS.
  const picture = Promise.race([
    notificationIcon(message.icon),
    new Promise<undefined>((resolve) =>
      setTimeout(() => resolve(undefined), ICON_WAIT_MS),
    ),
  ]);
  return alone(message.user, async () => {
    if (await onScreen(message.user, message.channelId)) return "viewed";
    const tag = tagOf(message.user, message.channelId);
    const phone = useInstallation.getState().mobile;
    const options: Options = {
      body: message.body,
      silent: !phone,
      tag,
      badge: BADGE,
      // Without it a newer message replaces the older one unnoticed.
      renotify: phone,
    };
    const registration: Registration | undefined = await activeServiceWorker();
    let before = 0;
    if (registration) {
      const there = await standing(registration, tag, message);
      // Showing it a second time would sound a second time.
      if (there.announced) return "none";
      before = there.count;
      const count = message.counted ? countOn(before, message.missed) : 0;
      try {
        await registration.showNotification(titleFor(message, count), {
          ...options,
          body: countedBody(message, count),
          icon: (await picture) ?? APP_ICON,
          data: {
            path: message.path,
            user: message.user,
            message: message.messageId,
            at: message.createdAt,
            ...(count ? { count } : {}),
          },
        });
        return "worker";
      } catch {
        // A desktop browser can still show it from the page.
      }
    }
    try {
      const earlier = shownByPage.get(tag);
      earlier?.notification.close();
      const count = message.counted
        ? countOn(Math.max(before, earlier?.count ?? 0), message.missed)
        : 0;
      const icon = await picture;
      const notification = new api(titleFor(message, count), {
        ...options,
        body: countedBody(message, count),
        ...(icon ? { icon } : {}),
      });
      shownByPage.set(tag, {
        notification,
        count,
        message: message.messageId,
      });
      notification.onclick = () => {
        notification.close();
        onClick();
      };
      // Dismissed: the next message of the conversation counts from one.
      notification.onclose = () => {
        if (shownByPage.get(tag)?.notification === notification)
          shownByPage.delete(tag);
      };
      return "page";
    } catch {
      // Permission revoked mid-flight, or a phone without an active worker.
      return "none";
    }
  }).catch(() => "none" as const);
}

/**
 * Take down what is on screen for an account that leaves, or for one of its
 * conversations once that is being read. Never more than that: what the worker
 * shows belongs to every window of the app, and a window that merely starts
 * (as after a tap, when the phone had discarded the app) must leave the
 * notifications of the other conversations alone. With `messageId` only the
 * one about that: a newer message's, shown in its place, stays.
 */
export function closeMessageNotifications(of: {
  user: string;
  channelId?: string;
  messageId?: string;
}): Promise<void> {
  const tag = tagOf(of.user, of.channelId);
  const meant = (shown: string) =>
    of.channelId === undefined ? shown.startsWith(tag) : shown === tag;
  const about = (message: unknown) =>
    of.messageId === undefined || message === of.messageId;
  for (const [shown, { notification, message }] of shownByPage) {
    if (!meant(shown) || !about(message)) continue;
    notification.close();
    shownByPage.delete(shown);
  }
  return alone(of.user, async () => {
    const registration: Registration | undefined = await activeServiceWorker();
    for (const shown of (await registration?.getNotifications()) ?? [])
      if (
        meant(shown.tag) &&
        about((shown.data as { message?: unknown } | null | undefined)?.message)
      )
        shown.close();
  }).catch(() => {
    // Nothing to clean up where the worker cannot list its notifications.
  });
}

/**
 * This window shows the conversation, until the returned function is called.
 * Its notification goes, and no window of the app raises a new one.
 */
function viewing(user: string, channelId: string): () => void {
  const withdraw = () => void closeMessageNotifications({ user, channelId });
  const locks = lockManager();
  if (!locks) {
    withdraw();
    return () => {};
  }
  let left = false;
  let leave = () => {};
  const until = new Promise<void>((resolve) => {
    leave = resolve;
  });
  const released = locks
    .request(viewingLock(user, channelId), { mode: "shared" }, () => {
      // Held from here on. A window that shows a notification after this
      // finds the lock; what one showed before this is taken away now.
      if (!left) withdraw();
      return until;
    })
    .catch(() => {
      if (!left) withdraw();
    });
  return () => {
    left = true;
    leave();
    letGo = Promise.all([letGo, released]);
  };
}

/**
 * A conversation that is on screen needs no notification. While the page is
 * visible and has the focus its notification is withdrawn and the other
 * windows of the app are kept from raising one; both again whenever the page
 * comes back that way with that conversation open (a phone user coming back
 * through the app switcher instead of the tap). A visible window without the
 * focus (behind another one, on a second monitor) is not being read: the
 * message stays unread there, so it is announced.
 */
export function silenceWhileViewing(
  user: string,
  channelId: string,
  page: Pick<
    Document,
    "hidden" | "addEventListener" | "removeEventListener"
  > & {
    hasFocus?: () => boolean;
  } = document,
  // Focus and blur come to the window, not to the document.
  focusEvents: Pick<
    EventTarget,
    "addEventListener" | "removeEventListener"
  > | null = typeof window === "undefined" ? null : window,
): () => void {
  let leave: (() => void) | undefined;
  const seen = () => {
    if (page.hidden || page.hasFocus?.() === false) {
      leave?.();
      leave = undefined;
    } else leave ??= viewing(user, channelId);
  };
  seen();
  page.addEventListener("visibilitychange", seen);
  focusEvents?.addEventListener("focus", seen);
  focusEvents?.addEventListener("blur", seen);
  return () => {
    page.removeEventListener("visibilitychange", seen);
    focusEvents?.removeEventListener("focus", seen);
    focusEvents?.removeEventListener("blur", seen);
    leave?.();
  };
}

/**
 * Follow a tap on a worker-shown notification inside the running app: sw.js
 * brings a window forward and names the conversation, the app changes route
 * itself. Nothing reloads, so a call survives.
 */
export function followNotificationTaps(app: {
  user: () => string | undefined;
  open: (path: string) => void;
}): () => void {
  if (typeof navigator === "undefined" || !navigator.serviceWorker)
    return () => {};
  const worker = navigator.serviceWorker;
  const follow = (event: MessageEvent) => {
    const data: unknown = event.data;
    if (data === null || typeof data !== "object") return;
    const { type, path, user } = data as Record<string, unknown>;
    if (type !== NOTIFICATION_OPEN || !isConversationPath(path)) return;
    if (typeof user !== "string" || user !== app.user()) return;
    app.open(path);
  };
  worker.addEventListener("message", follow);
  return () => worker.removeEventListener("message", follow);
}
