// The settings' view of Web Push (push.ts): whether it reaches this device.
import { useEffect, useState } from "react";

import type { NotificationPermissionState } from "../messages/notify.ts";
import { syncPush, type PushResult } from "./push.ts";

/** Whether push reaches this device, once notifications are allowed: it
 * syncs then, and says how that went. Null until it knows. */
export function usePushResult(
  state: NotificationPermissionState,
): PushResult | null {
  const [push, setPush] = useState<PushResult | null>(null);
  useEffect(() => {
    if (state !== "granted") return;
    let live = true;
    syncPush()
      .catch((): PushResult => "unavailable")
      .then((result) => {
        if (live) setPush(result);
      });
    return () => {
      live = false;
    };
  }, [state]);
  return push;
}
