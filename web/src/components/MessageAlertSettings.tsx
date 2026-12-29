import { Link } from "@tanstack/react-router";
import { useT } from "../i18n/catalog.ts";
import { notifications } from "../i18n/catalogs/notifications.ts";
import { useUserId } from "../auth/scope.ts";
import { useInstallation } from "../pwa/install.ts";
import { endNotificationOffer } from "../pwa/notificationOffer.ts";
import {
  notificationsShownOn,
  requestNotificationPermission,
  useNotificationPermission,
} from "../pwa/permission.ts";
import { resyncPush } from "../pwa/push.ts";
import { usePushResult } from "../pwa/usePushResult.ts";
import { playMessageSound } from "../voice/callSounds.ts";
import { PUSH_KINDS, useMediaSettings } from "../voice/settings.ts";
import { NotificationPermissionStatus } from "./NotificationPermission.tsx";
import { SettingsGroup } from "./SettingsGroup.tsx";
import { Button } from "./ui/Button.tsx";
import { Checkbox } from "./ui/Checkbox.tsx";
import { Switch } from "./ui/Switch.tsx";

/** How new messages reach this device: popups, system notifications, push,
 * sound. */
export function MessageAlertSettings() {
  const t = useT(notifications);
  const settings = useMediaSettings();
  const userId = useUserId();
  const permission = useNotificationPermission();
  const mobile = useInstallation().mobile;
  // Blocked by the browser, or a browser without notifications here: the
  // switch cannot turn them on, and never reads as if it had. The note
  // below says why and how to lift a block.
  const blocked = permission === "denied" || permission === "unsupported";
  const push = usePushResult(permission);
  // Push cannot reach this device, and its switches cannot change that:
  // why, under them, as under the browser notification switch.
  const pushNote = blocked
    ? "push.needsPermission"
    : push === "no_key"
      ? "permission.pushNotSetUp"
      : push === "unavailable"
        ? "push.unavailable"
        : push === "failed"
          ? "push.failed"
          : null;
  // Kept on this device, sent with every sync; the subscription and the
  // browser's permission stay (GEL-235).
  const choosePush = (
    change: Partial<Pick<typeof settings, "pushEnabled" | "pushKinds">>,
  ) => {
    settings.patch(change);
    void resyncPush();
  };
  return (
    <SettingsGroup section="messages" title={t("alerts.title")} scope="device">
      <Switch
        id="message-toasts"
        className="settings-row"
        label={t("alerts.toasts")}
        checked={settings.messageToasts}
        onChange={(event) =>
          settings.patch({ messageToasts: event.target.checked })
        }
      />
      <Switch
        id="voice-chat-preview"
        className="settings-row"
        label={t("alerts.voiceChat")}
        description={t("alerts.voiceChatHint")}
        checked={settings.voiceChatPreview}
        onChange={(event) =>
          settings.patch({ voiceChatPreview: event.target.checked })
        }
      />
      {/* What the browser allows sits under the switch it decides. */}
      <div className="settings-row-noted">
        <Switch
          id="desktop-notify"
          className="settings-row"
          label={t("alerts.desktop")}
          aria-describedby="desktop-notify-note"
          checked={notificationsShownOn(settings.desktopNotify, permission)}
          // Not `disabled`: it stays in the tab order, where its note says
          // why it cannot be turned on (GEL-514).
          aria-disabled={blocked || undefined}
          onClick={(event) => {
            if (blocked) event.preventDefault();
          }}
          onChange={(event) => {
            if (blocked) return;
            const desktopNotify = event.target.checked;
            settings.patch({ desktopNotify });
            // Set by hand: the offer has nothing left to ask, and goes if
            // it is up.
            if (userId) endNotificationOffer(userId);
            if (desktopNotify)
              void requestNotificationPermission().catch(() => {
                // The note below offers to ask again.
              });
          }}
        />
        <NotificationPermissionStatus id="desktop-notify-note" push={push} />
      </div>
      {/* Push while Gelabber is closed, and what it brings; the kinds hang
          on the switch. */}
      <div className="settings-row-noted">
        <Switch
          id="device-push"
          className="settings-row"
          label={t("push.device")}
          description={t("push.deviceHint")}
          aria-describedby={pushNote ? "device-push-note" : undefined}
          checked={settings.pushEnabled && !pushNote}
          // In the tab order with its reason, as the switch above.
          aria-disabled={pushNote ? true : undefined}
          onClick={(event) => {
            if (pushNote) event.preventDefault();
          }}
          onChange={(event) => {
            if (!pushNote) choosePush({ pushEnabled: event.target.checked });
          }}
        />
        {PUSH_KINDS.map((kind) => (
          <Checkbox
            key={kind}
            id={`push-kind-${kind}`}
            className="settings-row--dependent"
            label={t(`push.kind.${kind}`)}
            checked={settings.pushKinds.includes(kind)}
            disabled={!settings.pushEnabled || pushNote !== null}
            onChange={(event) =>
              choosePush({
                pushKinds: event.target.checked
                  ? [...settings.pushKinds, kind]
                  : settings.pushKinds.filter((other) => other !== kind),
              })
            }
          />
        ))}
        {pushNote ? (
          <p id="device-push-note" className="settings-row-note mt-2">
            {t(pushNote)}
          </p>
        ) : null}
      </div>
      {/* The sound, a way to hear it, and the switch that hangs on it,
          drawn under it rather than as its peer (GEL-514). */}
      <div className="settings-row-noted">
        <Switch
          id="message-sound"
          className="settings-row"
          label={t("alerts.sound")}
          // A phone plays no cue of its own: its notifications sound as the
          // device is set (useMessageToasts.ts `cue`).
          description={t(mobile ? "alerts.soundHintPhone" : "alerts.soundHint")}
          checked={settings.messageSound}
          onChange={(event) =>
            settings.patch({ messageSound: event.target.checked })
          }
        />
        {/* A phone plays no cue of its own: nothing to hear here. */}
        {mobile ? null : (
          <Button
            size="sm"
            disabled={
              !settings.messageSound ||
              settings.callSoundVolume === 0 ||
              settings.outputVolume === 0
            }
            onClick={playMessageSound}
          >
            {t("alerts.soundListen")}
          </Button>
        )}
        <Switch
          id="open-conversation-sound"
          className="settings-row settings-row--dependent"
          label={t("alerts.openSound")}
          description={t("alerts.openSoundHint")}
          checked={settings.openConversationSound}
          disabled={!settings.messageSound}
          onChange={(event) =>
            settings.patch({ openConversationSound: event.target.checked })
          }
        />
        {/* The browser plays these sounds itself: the system's Do Not
            Disturb holds its banners, not them (GEL-247). */}
        {mobile ? null : (
          <p className="settings-hint">{t("alerts.systemDnd")}</p>
        )}
        <p className="settings-hint">
          <Link
            to="/settings/$area"
            params={{ area: "audio" }}
            className="settings-link"
          >
            {t("alerts.callSoundsLink")}
          </Link>
        </p>
      </div>
      <Switch
        id="unread-dot"
        className="settings-row"
        label={t("alerts.unreadDot")}
        description={t("alerts.unreadDotHint")}
        checked={settings.unreadDot}
        onChange={(event) =>
          settings.patch({ unreadDot: event.target.checked })
        }
      />
    </SettingsGroup>
  );
}
