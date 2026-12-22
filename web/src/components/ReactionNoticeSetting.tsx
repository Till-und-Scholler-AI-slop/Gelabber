import { translate, useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { notifications } from "../i18n/catalogs/notifications.ts";
import {
  useChangeNotificationPrivacy,
  useNotificationPrivacy,
  type ReactionNotices,
} from "../messages/notificationPrivacy.ts";
import { SettingsGroup } from "./SettingsGroup.tsx";
import { RadioCard } from "./ui/RadioCard.tsx";
import { InlineStatus } from "./ui/InlineStatus.tsx";
import { useInlineStatus } from "./ui/useInlineStatus.ts";

const CHOICES: readonly ReactionNotices[] = ["off", "dms", "all"];

/** Where the account hears of reactions to its own messages (GEL-231). */
export function ReactionNoticeSetting() {
  const t = useT(notifications);
  const { data } = useNotificationPrivacy();
  const change = useChangeNotificationPrivacy();
  const status = useInlineStatus();
  return (
    <SettingsGroup
      section="reactions"
      title={t("reactions.title")}
      scope="account"
    >
      <div className="settings-choice-cards">
        {CHOICES.map((choice) => (
          // Not disabled while a choice saves: a disabled radio would drop
          // the keyboard focus that just picked it.
          <RadioCard
            key={choice}
            name="reaction-notices"
            label={t(`reactions.${choice}`)}
            checked={data?.reactions === choice}
            disabled={!data}
            onChange={async () => {
              if (!data) return;
              let saved = true;
              try {
                await change({
                  hide_content: data.hide_content,
                  reactions: choice,
                });
              } catch {
                saved = false;
              }
              status.show({
                tone: saved ? "success" : "error",
                message: translate(common, saved ? "saved" : "notSaved"),
              });
            }}
          />
        ))}
      </div>
      <p className="settings-hint">{t("reactions.hint")}</p>
      <InlineStatus status={status.status} />
    </SettingsGroup>
  );
}
