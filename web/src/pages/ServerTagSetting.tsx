import { SelectRow } from "../components/SettingsRows.tsx";
import { useServerTagChoices } from "../discover/serverTag.ts";
import { useT } from "../i18n/catalog.ts";
import { settings } from "../i18n/catalogs/settings.ts";

/** The server tag after the account's name (GEL-98). Shown once one of its
 * servers has a tag, or while its choice does not show. */
export function ServerTagSetting({
  picked,
  onPick,
}: {
  /** Not saved yet; undefined follows what is saved. */
  picked: string | null | undefined;
  onPick: (serverId: string | null | undefined) => void;
}) {
  const t = useT(settings);
  const { data } = useServerTagChoices(0);
  if (!data || (data.tags.length === 0 && data.server_id === null)) return null;
  const chosen = picked === undefined ? data.server_id : picked;
  const hidden =
    chosen !== null && !data.tags.some((tag) => tag.server_id === chosen);
  return (
    <SelectRow
      setting="tag"
      label={t("profile.tag.title")}
      hint={hidden ? t("profile.tag.hiddenHint") : t("profile.tag.hint")}
      options={[
        { value: "", label: t("profile.tag.none") },
        ...(hidden ? [{ value: chosen, label: t("profile.tag.hidden") }] : []),
        ...data.tags.map((tag) => ({
          value: tag.server_id,
          label: t("profile.tag.option", {
            tag: [tag.emoji, tag.text].filter(Boolean).join(" "),
            server: tag.name,
          }),
        })),
      ]}
      value={chosen ?? ""}
      onChange={(value) => {
        const next = value || null;
        onPick(next === data.server_id ? undefined : next);
      }}
    />
  );
}
