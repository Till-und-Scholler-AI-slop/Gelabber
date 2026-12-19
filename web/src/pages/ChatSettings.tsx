import { useState } from "react";

import { Modal } from "../components/Modal.tsx";
import { EmojiPickerLoader } from "../components/ReactionBar.tsx";
import { SettingsGroup } from "../components/SettingsGroup.tsx";
import { TypingStyleSetting } from "../components/TypingStyleSetting.tsx";
import { RadioCard } from "../components/ui/RadioCard.tsx";
import { Switch } from "../components/ui/Switch.tsx";
import { useT } from "../i18n/catalog.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import {
  SPOILER_CHOICES,
  useInterfacePreferences,
} from "../interface/preferences.ts";

/** Settings area "Chat" (GEL-344): what happens to a message being
 * written, what a double tap reacts with (GEL-100), how others see that
 * this account writes (GEL-81), and when spoilers show (GEL-112). */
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
      <DefaultReactionSetting />
      <TypingStyleSetting />
      <SettingsGroup title={t("chat.spoilers")} scope="device">
        <div className="settings-choice-cards">
          {SPOILER_CHOICES.map((choice) => (
            <RadioCard
              key={choice}
              name="spoilers"
              label={t(`chat.spoilers.${choice}`)}
              checked={preferences.spoilers === choice}
              onChange={() => preferences.patch({ spoilers: choice })}
            />
          ))}
        </div>
        <p className="settings-hint">{t("chat.spoilersHint")}</p>
      </SettingsGroup>
    </>
  );
}

/** The emoji a double tap on a message reacts with, on touch screens. */
function DefaultReactionSetting() {
  const t = useT(settings);
  const { defaultReaction, patch } = useInterfacePreferences();
  const [picking, setPicking] = useState(false);
  return (
    <SettingsGroup title={t("chat.reactions")} scope="device">
      <div className="settings-row settings-default-reaction">
        <span className="ui-choice-text">
          {t("chat.defaultReaction")}
          <small>{t("chat.defaultReactionHint")}</small>
        </span>
        <button
          type="button"
          aria-haspopup="dialog"
          aria-label={t("chat.defaultReactionLabel", {
            emoji: defaultReaction,
          })}
          onClick={() => setPicking(true)}
        >
          <span aria-hidden="true">{defaultReaction}</span>
        </button>
      </div>
      <Modal
        open={picking}
        onClose={() => setPicking(false)}
        title={t("chat.defaultReaction")}
        wide
      >
        {picking ? (
          <EmojiPickerLoader
            marked={new Set([defaultReaction])}
            onSelect={(emoji) => {
              patch({ defaultReaction: emoji });
              setPicking(false);
            }}
          />
        ) : null}
      </Modal>
    </SettingsGroup>
  );
}
