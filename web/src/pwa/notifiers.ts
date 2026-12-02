// Who announces the account's messages (GEL-125). The windows of this
// browser agree among themselves through Web Locks (notifications.ts); the
// desktop app and the other devices are heard through the gateway's `nf`:
// the conversations some client of the account shows in front, and whether
// the desktop app is connected with its notifications on. While it is, it
// announces and the browser stays quiet, so one message raises one
// notification. The native app reads the same frame
// (desktop/client/src/store.rs `notifiers`).
import { useEffect } from "react";

import { getGateway } from "../ws/client.ts";

export type Notifiers = { front: ReadonlySet<string>; native: boolean };

const NONE: Notifiers = { front: new Set(), native: false };
let current: Notifiers = NONE;

/** What an `nf` frame says. A malformed one says nothing. */
export function notifiersOf(frame: {
  front?: unknown;
  native?: unknown;
}): Notifiers {
  const front = Array.isArray(frame.front)
    ? frame.front.filter((id): id is string => typeof id === "string")
    : [];
  return { front: new Set(front), native: frame.native === true };
}

/** Why this window leaves a message's system notification (and its sound)
 * to another client: one shows the conversation in front (`viewed`), or the
 * desktop app is connected and announces it (`native`). `null`: this window
 * decides as before. */
export function announcedElsewhere(
  channelId: string,
  notifiers: Notifiers = current,
): "viewed" | "native" | null {
  if (notifiers.front.has(channelId)) return "viewed";
  if (notifiers.native) return "native";
  return null;
}

/** Mounted once per signed-in account: a new socket starts from nothing
 * until the server says otherwise, and so does a change of account. */
export function useNotifiersBridge(userId: string | null): void {
  useEffect(() => {
    current = NONE;
    if (!userId) return undefined;
    const gateway = getGateway();
    const offReady = gateway.onReady(() => {
      current = NONE;
    });
    const offAccount = gateway.onAccount((frame) => {
      if (frame.op === "nf") current = notifiersOf(frame);
    });
    return () => {
      offReady();
      offAccount();
      current = NONE;
    };
  }, [userId]);
}
