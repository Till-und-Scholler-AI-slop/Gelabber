import { useId } from "react";

import { SettingsGroup } from "../components/SettingsGroup.tsx";
import { Select } from "../components/ui/Select.tsx";
import {
  useChooseServerTag,
  useServerTagChoices,
} from "../discover/serverTag.ts";
import { useT } from "../i18n/catalog.ts";
import { settings } from "../i18n/catalogs/settings.ts";

/** The server tag after the account's name (GEL-98), saved at once. Shown
 * once one of its servers has a tag, or while its choice does not show. */
export function ServerTagSetting() {
  const t = useT(settings);
  const id = useId();
  const { data } = useServerTagChoices(0);
  const choose = useChooseServerTag();
  if (!data || (data.tags.length === 0 && data.server_id === null)) return null;
  const chosen = choose.isPending ? choose.variables : data.server_id;
  const hidden =
    chosen !== null && !data.tags.some((tag) => tag.server_id === chosen);
  return (
    <SettingsGroup title={t("profile.tag.title")} scope="account">
      <div className="settings-row settings-row--stacked">
        <label htmlFor={id} className="ui-choice-text">
          {t("profile.tag.label")}
          <small>{t("profile.tag.hint")}</small>
        </label>
        <Select
          id={id}
          value={chosen ?? ""}
          disabled={choose.isPending}
          aria-describedby={hidden ? `${id}-hidden` : undefined}
          onChange={(event) => choose.mutate(event.target.value || null)}
        >
          <option value="">{t("profile.tag.none")}</option>
          {hidden ? (
            <option value={chosen}>{t("profile.tag.hidden")}</option>
          ) : null}
          {data.tags.map((tag) => (
            <option key={tag.server_id} value={tag.server_id}>
              {t("profile.tag.option", {
                tag: [tag.emoji, tag.text].filter(Boolean).join(" "),
                server: tag.name,
              })}
            </option>
          ))}
        </Select>
        {hidden ? (
          <p id={`${id}-hidden`} className="settings-hint">
            {t("profile.tag.hiddenHint")}
          </p>
        ) : null}
      </div>
      {choose.isError ? (
        <p role="alert" className="ui-field-error">
          {t("profile.tag.failed")}
        </p>
      ) : null}
    </SettingsGroup>
  );
}
