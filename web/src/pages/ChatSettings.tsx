import { SettingsGroup } from "../components/SettingsGroup.tsx";
import { TypingStyleSetting } from "../components/TypingStyleSetting.tsx";
import { Switch } from "../components/ui/Switch.tsx";
import { useT } from "../i18n/catalog.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import { useInterfacePreferences } from "../interface/preferences.ts";

/** Settings area "Chat" (GEL-344): what happens to a message being
 * written, and how others see that it is (GEL-81). */
export function ChatSettings() {
  const t = useT(settings);
  const preferences = useInterfacePreferences();
  return (
    <>
      <SettingsGroup title={t("chat.writing")} scope="device">
        <Switch
          className="settings-row"
          label={t("chat.emoticons")}
          description={t("chat.emoticonsHint")}
          checked={preferences.emoticons}
          onChange={(event) =>
            preferences.patch({ emoticons: event.target.checked })
          }
        />
      </SettingsGroup>
      <TypingStyleSetting />
    </>
  );
}
