import { useEffect, useState } from "react";

import {
  notificationPermissionText,
  type NotificationPermissionState,
} from "../messages/notify.ts";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { notifications } from "../i18n/catalogs/notifications.ts";
import { useInstallation } from "../pwa/install.ts";
import {
  requestNotificationPermission,
  useNotificationPermission,
} from "../pwa/permission.ts";
import { syncPush, type PushResult } from "../pwa/push.ts";
import { Button } from "./ui/Button.tsx";

/** What arrives while Gelabber is closed, once that is known. */
function pushNote(
  state: NotificationPermissionState,
  push: PushResult | null,
  mobile: boolean,
):
  | "permission.pushOn"
  | "permission.pushNotSetUp"
  | "permission.pushAfterAllow"
  | "permission.whileRunning"
  | null {
  if (state === "granted" && push === "on") return "permission.pushOn";
  // The operator set up no push: so on every device (GEL-219).
  if (state === "granted" && push === "no_key")
    return "permission.pushNotSetUp";
  if (!mobile) return null;
  if (state === "default") return "permission.pushAfterAllow";
  return state === "granted" && push !== null
    ? "permission.whileRunning"
    : null;
}

/** `id` names the status line, for the switch it describes. */
export function NotificationPermissionStatus({ id }: { id?: string }) {
  const t = useT(notifications);
  const tc = useT(chat);
  // Shared with the switch above it, which follows the same answer.
  const state = useNotificationPermission();
  const [pending, setPending] = useState(false);
  const [failed, setFailed] = useState(false);
  const device = useInstallation();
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
  const note = pushNote(state, push, device.mobile);
  const request = async () => {
    if (state === "unsupported") return;
    setPending(true);
    setFailed(false);
    try {
      // Called straight from the click: browsers only ask on a user gesture.
      await requestNotificationPermission();
    } catch {
      setFailed(true);
    } finally {
      setPending(false);
    }
  };
  return (
    <div className="settings-row-note">
      <p id={id} role="status">
        {/* Blocked is the one broken state on the page: it says so first,
            in the page's text colour, before how to lift it here. */}
        {state === "denied" && device.secure ? (
          <span className="settings-row-note__state">
            <span className="settings-row-note__dot" aria-hidden="true" />
            {tc("permission.blocked")}
          </span>
        ) : null}
        {notificationPermissionText(state, {
          secure: device.secure,
          ios: device.ios,
          standalone: device.standalone,
          mobile: device.mobile,
        })}
      </p>
      {note ? <p className="mt-2">{t(note)}</p> : null}
      {state === "default" && (
        <Button
          size="sm"
          className="mt-2"
          pending={pending}
          onClick={() => void request()}
        >
          {t("permission.allow")}
        </Button>
      )}
      {failed && <p role="alert">{t("permission.failed")}</p>}
    </div>
  );
}
