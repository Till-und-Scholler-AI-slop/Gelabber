// The settings' view of Web Push (push.ts): whether it reaches this device.
import { useEffect, useState } from "react";

import { ApiError } from "../api/client.ts";
import type { NotificationPermissionState } from "../messages/notify.ts";
import { syncPush, type PushResult } from "./push.ts";

/** `failed`: the server could not be asked, which may pass. */
export type PushState = PushResult | "failed";

/** Whether push reaches this device, once notifications are allowed: it
 * syncs then, and says how that went. Null until it knows. */
export function usePushResult(
  state: NotificationPermissionState,
): PushState | null {
  const [push, setPush] = useState<PushState | null>(null);
  useEffect(() => {
    if (state !== "granted") return;
    let live = true;
    syncPush()
      // Anything else is the browser refusing the subscription.
      .catch((error: unknown): PushState =>
        error instanceof ApiError ? "failed" : "unavailable",
      )
      .then((result) => {
        if (live) setPush(result);
      });
    return () => {
      live = false;
    };
  }, [state]);
  return push;
}
