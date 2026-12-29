// Web Push (#243): with notifications allowed, the browser subscribes with
// its vendor's push service and the server sends there what the
// notification levels ask for (direct messages, mentions, and every message
// of a channel at "all") while no page of the app is in front. public/sw.js
// shows them. Where no service worker runs (vite dev, plain HTTP) or the
// server has no key, nothing changes. Each sync also says whether this
// device wants push at all and of which kinds (GEL-235, voice/settings.ts);
// turning it off keeps the permission and the subscription.
import { useEffect } from "react";

import { api } from "../api/client.ts";
import { useMediaSettings } from "../voice/settings.ts";
import { activeServiceWorker } from "./register.ts";

/** Where the worker finds this device's push choice: it cannot read the
 * settings (`renewSubscription` in public/sw.js, GEL-797). */
export const PUSH_CHOICE_CACHE = "gelabber-push-choice";
export const PUSH_CHOICE_URL = "/push-choice";

type PushRegistration = Pick<ServiceWorkerRegistration, "pushManager">;

/** `off`: notifications are not allowed; `unavailable`: no service worker
 * here; `no_key`: the server has no push set up (GEL-219). */
export type PushResult = "on" | "off" | "unavailable" | "no_key";

export function decodeKey(key: string): Uint8Array<ArrayBuffer> {
  const base64 = key.replace(/-/g, "+").replace(/_/g, "/");
  const raw = atob(base64 + "=".repeat((4 - (base64.length % 4)) % 4));
  const bytes = new Uint8Array(new ArrayBuffer(raw.length));
  for (let i = 0; i < raw.length; i += 1) bytes[i] = raw.charCodeAt(i);
  return bytes;
}

function sameKey(current: ArrayBuffer | null | undefined, key: Uint8Array) {
  if (!current) return false;
  const bytes = new Uint8Array(current);
  return bytes.length === key.length && bytes.every((b, i) => b === key[i]);
}

/** Leaves the choice for the worker. Without it a renewed subscription takes
 * every push until the next start. */
async function keepChoice(): Promise<void> {
  const { pushEnabled, pushKinds } = useMediaSettings.getState();
  const choice = Response.json({ enabled: pushEnabled, kinds: pushKinds });
  try {
    const cache = await caches.open(PUSH_CHOICE_CACHE);
    await cache.put(PUSH_CHOICE_URL, choice);
  } catch {
    // No room, or storage is blocked.
  }
}

/**
 * Subscribe this browser and tell the server, for the signed-in session.
 * Again on every start: a subscription follows the session that sent it, so
 * the server drops it on sign-out and another account can take it over.
 */
export async function syncPush(
  registration?: PushRegistration,
): Promise<PushResult> {
  if (
    typeof Notification === "undefined" ||
    Notification.permission !== "granted"
  )
    return "off";
  const worker = registration ?? (await activeServiceWorker());
  if (!worker?.pushManager) return "unavailable";
  await keepChoice();
  const { key } = await api<{ key: string | null }>("/push/key");
  if (!key) return "no_key";
  const serverKey = decodeKey(key);
  let subscription = await worker.pushManager.getSubscription();
  if (
    subscription &&
    !sameKey(subscription.options.applicationServerKey, serverKey)
  ) {
    // The server got a new key; the old subscription is of no use.
    await subscription.unsubscribe().catch(() => false);
    subscription = null;
  }
  subscription ??= await worker.pushManager.subscribe({
    userVisibleOnly: true,
    applicationServerKey: serverKey,
  });
  const { endpoint, keys } = subscription.toJSON();
  // Read as it is sent: a change made meanwhile goes with it.
  const { pushEnabled, pushKinds } = useMediaSettings.getState();
  await api("/push/subscriptions", {
    method: "POST",
    body: { endpoint, keys, enabled: pushEnabled, kinds: pushKinds },
  });
  return "on";
}

let resyncing: Promise<unknown> = Promise.resolve();

/** This device's push choice changed: tell the server, one sync after the
 * other, so the last choice is the one that stays. Push is extra: a
 * failure waits for the next sync. */
export function resyncPush(): Promise<unknown> {
  resyncing = resyncing.then(() => syncPush()).catch(() => undefined);
  return resyncing;
}

/** Subscribe once per account, and as soon as notifications get allowed. */
export function usePushSubscription(userId: string | null): void {
  useEffect(() => {
    if (!userId || typeof Notification === "undefined") return undefined;
    let done = false;
    const check = () => {
      if (done || Notification.permission !== "granted") return;
      done = true;
      void syncPush().catch(() => {
        // Push is extra. Try again on the next start.
      });
    };
    check();
    window.addEventListener("focus", check);
    document.addEventListener("visibilitychange", check);
    return () => {
      window.removeEventListener("focus", check);
      document.removeEventListener("visibilitychange", check);
    };
  }, [userId]);
}
