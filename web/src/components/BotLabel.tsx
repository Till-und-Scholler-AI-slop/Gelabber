import { useT } from "../i18n/catalog.ts";
import { members } from "../i18n/catalogs/members.ts";
import "./botLabel.css";

/** "Bot" after the name of a bot (GEL-292), nothing after a person's. */
export function BotLabel({ of }: { of: { bot?: boolean } | null | undefined }) {
  const t = useT(members);
  return of?.bot ? <span className="bot-label">{t("bot.label")}</span> : null;
}
