// Einstellungen → Benachrichtigungen: the servers with a notification
// setting of their own, each with its level and the way to its dialog
// (NotificationSettingsDialog.tsx), which links back here (GEL-210).

import { useT } from "../i18n/catalog.ts";
import { notifications } from "../i18n/catalogs/notifications.ts";
import {
  useMuteClock,
  useNotificationSettings,
} from "../messages/notificationSettings.ts";
import { isMuted } from "../messages/notifyLevel.ts";
import { useServers } from "../servers/queries.ts";
import { BellOffIcon } from "./Icons.tsx";
import { levelHint, mutedLine } from "./notificationActions.ts";
import {
  openNotificationSettings,
  type NotificationTarget,
} from "./notificationTarget.ts";
import { SettingsGroup } from "./SettingsGroup.tsx";
import { Button } from "./ui/Button.tsx";
import "./notificationSettings.css";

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
    <SettingsGroup section="servers" title={t("servers.title")} scope="account">
      {rows.length === 0 ? (
        <p className="settings-hint">{t("servers.none")}</p>
      ) : (
        <ul className="notify-channels">
          {rows.map(({ target, setting, level }) => (
            <li key={target.id} className="notify-channel">
              <div className="flex min-w-0 flex-col">
                <span className="notify-channel-name">{target.name}</span>
                <span className="ui-hint">{level}</span>
                {isMuted(setting, now) ? (
                  <span className="ui-hint inline-flex items-center gap-1">
                    <BellOffIcon size={14} />
                    {mutedLine(setting.muted_until)}
                  </span>
                ) : null}
              </div>
              <Button
                size="sm"
                aria-haspopup="dialog"
                aria-label={t("servers.changeLabel", { name: target.name })}
                onClick={() => openNotificationSettings(target)}
              >
                {t("servers.change")}
              </Button>
            </li>
          ))}
        </ul>
      )}
    </SettingsGroup>
  );
}
