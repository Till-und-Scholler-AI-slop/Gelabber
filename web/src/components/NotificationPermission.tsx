import { useState } from "react";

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
import type { PushState } from "../pwa/usePushResult.ts";
import { Button } from "./ui/Button.tsx";

/** What arrives while Gelabber is closed, once that is known. */
function pushNote(
  state: NotificationPermissionState,
  push: PushState | null,
  mobile: boolean,
): "permission.pushAfterAllow" | "permission.whileRunning" | null {
  if (!mobile) return null;
  if (state === "default") return "permission.pushAfterAllow";
  return state === "granted" && push !== null && push !== "failed"
    ? "permission.whileRunning"
    : null;
}

/** `id` names the status line, for the switch it describes; `push` is
 * `usePushResult`'s answer (pwa/usePushResult.ts). */
export function NotificationPermissionStatus({
  id,
  push,
}: {
  id?: string;
  push: PushState | null;
}) {
  const t = useT(notifications);
  const tc = useT(chat);
  // Shared with the switch above it, which follows the same answer.
  const state = useNotificationPermission();
  const [pending, setPending] = useState(false);
  const [failed, setFailed] = useState(false);
  const device = useInstallation();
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
  if (state === "granted" && !note) return null;
  return (
    <div className="setting-note">
      <p id={id} role="status">
        {/* Blocked is the one broken state on the page: it says so first,
            in the page's text colour, before how to lift it here. */}
        {state === "denied" && device.secure ? (
          <span className="setting-note__state">
            <span className="setting-note__dot" aria-hidden="true" />
            {tc("permission.blocked")}
          </span>
        ) : null}
        {state === "granted"
          ? null
          : notificationPermissionText(state, {
              secure: device.secure,
              ios: device.ios,
              standalone: device.standalone,
              mobile: device.mobile,
            })}
      </p>
      {note ? <p>{t(note)}</p> : null}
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
