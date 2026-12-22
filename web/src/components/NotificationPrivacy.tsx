import { useState } from "react";

import {
  useChangeNotificationPrivacy,
  useNotificationPrivacy,
  type NotificationPrivacy,
} from "../messages/notificationPrivacy.ts";
import { useT } from "../i18n/catalog.ts";
import { notifications } from "../i18n/catalogs/notifications.ts";
import { SettingsGroup } from "./SettingsGroup.tsx";
import { Switch } from "./ui/Switch.tsx";

/** One of the account's notification switches, saved on its own. */
function useAccountSwitch() {
  const { data, isPending } = useNotificationPrivacy();
  const change = useChangeNotificationPrivacy();
  const [saving, setSaving] = useState(false);
  const [failed, setFailed] = useState(false);
  const toggle = async (next: Partial<NotificationPrivacy>) => {
    setSaving(true);
    setFailed(false);
    try {
      await change(next);
    } catch {
      setFailed(true);
    } finally {
      setSaving(false);
    }
  };
  return { data, busy: isPending || saving, failed, toggle };
}

/** The account's switch for notifications without the message (#268). */
export function NotificationPrivacySetting() {
  const t = useT(notifications);
  const { data, busy, failed, toggle } = useAccountSwitch();
  return (
    <SettingsGroup
      section="lock-screen"
      title={t("privacy.title")}
      scope="account"
    >
      <Switch
        className="settings-row"
        label={t("privacy.hideContent")}
        description={t("privacy.hideContentHint")}
        checked={data?.hide_content ?? false}
        disabled={busy}
        onChange={(event) =>
          void toggle({ hide_content: event.target.checked })
        }
      />
      {failed && (
        <p role="alert" className="ui-field-error">
          {t("privacy.failed")}
        </p>
      )}
    </SettingsGroup>
  );
}

/** The account's Live notices (GEL-235), for the servers without a choice
 * of their own; those follow the level "all" (liveNotices.ts
 * `liveWanted`). */
export function LiveNoticeSetting() {
  const t = useT(notifications);
  const { data, busy, failed, toggle } = useAccountSwitch();
  return (
    <SettingsGroup section="live" title={t("live.title")} scope="account">
      <Switch
        id="account-live-notices"
        className="settings-row"
        label={t("live.notices")}
        description={t("live.account.hint")}
        checked={data?.live_notices ?? true}
        disabled={busy}
        onChange={(event) =>
          void toggle({ live_notices: event.target.checked })
        }
      />
      {failed && (
        <p role="alert" className="ui-field-error">
          {t("privacy.failed")}
        </p>
      )}
    </SettingsGroup>
  );
}
