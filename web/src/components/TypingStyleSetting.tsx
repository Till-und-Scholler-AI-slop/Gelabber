import { useSession } from "../auth/session.ts";
import { translate, useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import {
  useChangeTypingStyle,
  useTypingStyle,
} from "../messages/typingStyle.ts";
import { TYPING_STYLES, formatTyping } from "../ws/live.ts";
import { SettingsGroup } from "./SettingsGroup.tsx";
import { TypingDots } from "./TypingDots.tsx";
import { InlineStatus } from "./ui/InlineStatus.tsx";
import { RadioCard } from "./ui/RadioCard.tsx";
import { useInlineStatus } from "./ui/useInlineStatus.ts";

/** "My typing indicator" (GEL-81): the style others see while only this
 * account types, with the line they see below. */
export function TypingStyleSetting() {
  const t = useT(settings);
  const name = useSession((state) => state.user?.name ?? "");
  const { data } = useTypingStyle();
  const change = useChangeTypingStyle();
  const status = useInlineStatus();
  if (data === null) return null;
  const shown = change.isPending ? change.variables : data?.style;
  return (
    <SettingsGroup title={t("chat.typingStyle")} scope="account">
      <div className="settings-choice-cards">
        {TYPING_STYLES.map((style) => (
          // Not disabled while a choice saves: a disabled radio would drop
          // the keyboard focus that just picked it.
          <RadioCard
            key={style}
            name="typing-style"
            label={t(`chat.typingStyle.${style}`)}
            checked={shown === style}
            disabled={!data}
            onChange={() =>
              change.mutate(style, {
                onSettled: (_saved, error) =>
                  status.show({
                    tone: error ? "error" : "success",
                    message: translate(common, error ? "notSaved" : "saved"),
                  }),
              })
            }
          />
        ))}
      </div>
      <p className="settings-typing-preview" aria-hidden="true">
        <TypingDots style={shown ?? "dots"} />
        <span className="truncate">{formatTyping([name])}</span>
      </p>
      <p className="settings-hint">{t("chat.typingStyleHint")}</p>
      <InlineStatus status={status.status} />
    </SettingsGroup>
  );
}
