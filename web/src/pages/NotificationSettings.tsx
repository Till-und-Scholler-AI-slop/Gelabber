// Settings › Benachrichtigungen (GEL-919): what the browser announces on this
// device and what plays a sound, by kind; what the account is told of
// anywhere; how things show in the app; and the servers with a level of
// their own.

import { useState } from "react";

import { useUserId } from "../auth/scope.ts";
import { BellOffIcon } from "../components/Icons.tsx";
import { levelHint, mutedLine } from "../components/notificationActions.ts";
import { NotificationPermissionStatus } from "../components/NotificationPermission.tsx";
import {
  openNotificationSettings,
  type NotificationTarget,
} from "../components/notificationTarget.ts";
import {
  PageRow,
  SelectRow,
  SettingRow,
  SettingsGroup,
  SwitchRow,
} from "../components/SettingsRows.tsx";
import { Button } from "../components/ui/Button.tsx";
import { Switch } from "../components/ui/Switch.tsx";
import { useT } from "../i18n/catalog.ts";
import { notifications } from "../i18n/catalogs/notifications.ts";
import { settings as settingsTexts } from "../i18n/catalogs/settings.ts";
import {
  useChangeNotificationPrivacy,
  useNotificationPrivacy,
  type NotificationPrivacy,
  type ReactionNotices,
} from "../messages/notificationPrivacy.ts";
import {
  useMuteClock,
  useNotificationSettings,
} from "../messages/notificationSettings.ts";
import { isMuted } from "../messages/notifyLevel.ts";
import {
  disableSystemIdle,
  enableSystemIdle,
  systemIdleSupported,
  useSystemIdle,
} from "../presence/systemIdle.ts";
import { useInstallation } from "../pwa/install.ts";
import { endNotificationOffer } from "../pwa/notificationOffer.ts";
import {
  notificationsShownOn,
  requestNotificationPermission,
  useNotificationPermission,
} from "../pwa/permission.ts";
import { resyncPush } from "../pwa/push.ts";
import { usePushResult } from "../pwa/usePushResult.ts";
import { useServers } from "../servers/queries.ts";
import { previewMessageSound } from "../voice/callSounds.ts";
import {
  PUSH_KINDS,
  useMediaSettings,
  type PushKind,
} from "../voice/settings.ts";

export function NotificationSettings() {
  return (
    <>
      <DeviceAlerts />
      <AccountNotices />
      <InAppAlerts />
      <ServerNotificationLevels />
      <PresenceSetting />
    </>
  );
}

/** With a kind added or taken out, in their order. */
const toggled = (kinds: readonly PushKind[], kind: PushKind) =>
  PUSH_KINDS.filter((other) => (other === kind) !== kinds.includes(other));

/** What reaches this device, and how. */
export function DeviceAlerts() {
  const t = useT(notifications);
  const ts = useT(settingsTexts);
  const settings = useMediaSettings();
  const userId = useUserId();
  const permission = useNotificationPermission();
  const mobile = useInstallation().mobile;
  // Blocked by the browser, or a browser without notifications here: the
  // switch cannot turn them on, and never reads as if it had. The note
  // below says why and how to lift a block.
  const blocked = permission === "denied" || permission === "unsupported";
  const push = usePushResult(permission);
  // Push cannot reach this device, and its switch cannot change that.
  const noPush =
    push === "no_key"
      ? "permission.pushNotSetUp"
      : push === "unavailable"
        ? "push.unavailable"
        : push === "failed"
          ? "push.failed"
          : null;
  const shown = notificationsShownOn(settings.desktopNotify, permission);
  const pushed = settings.pushEnabled && !noPush && !blocked;
  return (
    <SettingsGroup>
      <SwitchRow
        id="desktop-notify"
        setting="system"
        label={t("alerts.system")}
        checked={shown}
        blocked={blocked}
        describedBy="desktop-notify-note"
        onChange={(desktopNotify) => {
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
      {/* Off keeps the subscription and the browser's permission (GEL-235). */}
      {blocked ? null : (
        <SwitchRow
          id="device-push"
          setting="push"
          label={t("push.device")}
          hint={noPush ? t(noPush) : null}
          checked={pushed}
          blocked={noPush !== null}
          onChange={(pushEnabled) => {
            settings.patch({ pushEnabled });
            void resyncPush();
          }}
        />
      )}
      <table className="notify-kinds" data-setting="kinds">
        <thead>
          <tr>
            <td />
            <th scope="col">{t("column.notice")}</th>
            {/* A phone plays no cue of its own. */}
            {mobile ? null : <th scope="col">{t("column.sound")}</th>}
          </tr>
        </thead>
        <tbody>
          {PUSH_KINDS.map((kind) => {
            const name = t(`kind.${kind}`);
            return (
              <tr key={kind}>
                <th scope="row">{name}</th>
                <td>
                  <Switch
                    id={`notice-${kind}`}
                    aria-label={`${name}: ${t("column.notice")}`}
                    checked={settings.pushKinds.includes(kind)}
                    disabled={!shown && !pushed}
                    onChange={() => {
                      settings.patch({
                        pushKinds: toggled(settings.pushKinds, kind),
                      });
                      void resyncPush();
                    }}
                  />
                </td>
                {mobile ? null : (
                  <td>
                    <Switch
                      id={`sound-${kind}`}
                      aria-label={`${name}: ${t("column.sound")}`}
                      checked={settings.soundKinds.includes(kind)}
                      onChange={() =>
                        settings.patch({
                          soundKinds: toggled(settings.soundKinds, kind),
                        })
                      }
                    />
                  </td>
                )}
              </tr>
            );
          })}
        </tbody>
      </table>
      {mobile ? null : (
        <SettingRow setting="sound" label={t("alerts.sound")}>
          <Button
            size="sm"
            disabled={
              settings.callSoundVolume === 0 || settings.outputVolume === 0
            }
            onClick={previewMessageSound}
          >
            {t("alerts.soundListen")}
          </Button>
        </SettingRow>
      )}
      <PageRow area="sounds" label={ts("area.sounds.label")} />
    </SettingsGroup>
  );
}

const REACTIONS: readonly ReactionNotices[] = ["off", "dms", "all"];

/** What the account decides for all its devices: who is told of reactions
 * (GEL-231), and of a Live on the servers without a choice of their own
 * (GEL-235, liveNotices.ts `liveWanted`). */
export function AccountNotices() {
  const t = useT(notifications);
  const { data } = useNotificationPrivacy();
  const change = useChangeNotificationPrivacy();
  const [failed, setFailed] = useState(false);
  const save = async (next: Partial<NotificationPrivacy>) => {
    setFailed(false);
    await change(next).catch(() => setFailed(true));
  };
  return (
    <SettingsGroup>
      <SelectRow
        id="reaction-notices"
        setting="reactions"
        label={t("reactions.title")}
        options={REACTIONS.map((value) => ({
          value,
          label: t(`reactions.${value}`),
        }))}
        value={data?.reactions}
        disabled={!data}
        onChange={(reactions) => void save({ reactions })}
      />
      <SwitchRow
        id="account-live-notices"
        setting="live-notices"
        label={t("live.notices")}
        checked={data?.live_notices ?? true}
        disabled={!data}
        onChange={(live_notices) => void save({ live_notices })}
      />
      {failed ? (
        <p role="alert" className="ui-field-error">
          {t("privacy.failed")}
        </p>
      ) : null}
    </SettingsGroup>
  );
}

function InAppAlerts() {
  const t = useT(notifications);
  const settings = useMediaSettings();
  const mobile = useInstallation().mobile;
  return (
    <SettingsGroup title={t("inApp.title")}>
      <SwitchRow
        id="message-toasts"
        setting="popup"
        label={t("alerts.toasts")}
        checked={settings.messageToasts}
        onChange={(messageToasts) => settings.patch({ messageToasts })}
      />
      <SwitchRow
        id="voice-chat-preview"
        setting="voice-chat"
        label={t("alerts.voiceChat")}
        checked={settings.voiceChatPreview}
        onChange={(voiceChatPreview) => settings.patch({ voiceChatPreview })}
      />
      {mobile ? null : (
        <SwitchRow
          id="open-conversation-sound"
          setting="open-sound"
          label={t("alerts.openSound")}
          checked={settings.openConversationSound}
          disabled={settings.soundKinds.length === 0}
          onChange={(openConversationSound) =>
            settings.patch({ openConversationSound })
          }
        />
      )}
      <SwitchRow
        id="unread-dot"
        setting="unread-dot"
        label={t("alerts.unreadDot")}
        hint={t("alerts.unreadDotHint")}
        checked={settings.unreadDot}
        onChange={(unreadDot) => settings.patch({ unreadDot })}
      />
    </SettingsGroup>
  );
}

/** The servers with a notification setting of their own, each with its level
 * and the way to its dialog (NotificationSettingsDialog.tsx), which links
 * back here (GEL-210). */
export function ServerNotificationLevels() {
  const t = useT(notifications);
  const { data: settings } = useNotificationSettings();
  const { data: servers } = useServers();
  const now = useMuteClock();
  if (!settings || !servers) return null;
  const own = new Map(
    settings
      .filter((row) => row.scope === "server")
      .map((row) => [row.id, row]),
  );
  // In the rail's order.
  const rows = servers.flatMap((server) => {
    const setting = own.get(server.id);
    if (!setting) return [];
    const target: NotificationTarget = {
      scope: "server",
      id: server.id,
      name: server.name,
    };
    const level = levelHint(target, setting.level, {
      level: server.default_notify_level ?? "all",
      from: "server",
    });
    return [{ target, setting, level }];
  });
  return (
    <SettingsGroup setting="servers" title={t("servers.title")}>
      {rows.length === 0 ? (
        <p className="setting-hint">{t("servers.none")}</p>
      ) : (
        rows.map(({ target, setting, level }) => (
          <SettingRow
            key={target.id}
            label={target.name}
            hint={
              isMuted(setting, now) ? (
                <span className="inline-flex items-center gap-1">
                  {level}
                  <BellOffIcon size={14} />
                  {mutedLine(setting.muted_until)}
                </span>
              ) : (
                level
              )
            }
          >
            <Button
              size="sm"
              aria-haspopup="dialog"
              aria-label={t("servers.changeLabel", { name: target.name })}
              onClick={() => openNotificationSettings(target)}
            >
              {t("servers.change")}
            </Button>
          </SettingRow>
        ))
      )}
    </SettingsGroup>
  );
}

/** Counting input in other programs before the user reads as away (GEL-105),
 * where the browser can. */
function PresenceSetting() {
  const t = useT(settingsTexts);
  const { enabled, denied } = useSystemIdle();
  if (!systemIdleSupported()) return null;
  return (
    <SettingsGroup setting="away" title={t("presence.title")}>
      <SwitchRow
        label={t("presence.system")}
        hint={t("presence.systemHint")}
        checked={enabled}
        onChange={(on) => {
          // The permission prompt needs this click.
          if (on) void enableSystemIdle();
          else disableSystemIdle();
        }}
      />
      {denied ? (
        <p role="alert" className="ui-field-error">
          {t("presence.denied")}
        </p>
      ) : null}
    </SettingsGroup>
  );
}
