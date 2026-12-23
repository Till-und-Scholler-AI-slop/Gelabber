import { useT } from "../i18n/catalog.ts";
import { members } from "../i18n/catalogs/members.ts";
import "./botLabel.css";

/** "Bot" after the name of a bot (GEL-292), "Webhook" after a webhook's
 * (GEL-337), nothing after a person's. */
export function BotLabel({
  of,
}: {
  of: { bot?: boolean; webhook?: boolean } | null | undefined;
}) {
  const t = useT(members);
  if (!of?.bot && !of?.webhook) return null;
  return (
    <span className="bot-label">
      {t(of.webhook ? "webhook.label" : "bot.label")}
    </span>
  );
}
