import { useT } from "../i18n/catalog.ts";
import { blocks } from "../i18n/catalogs/blocks.ts";

/** "Blockierte Nachricht · Anzeigen" in place of a blocked run. */
export function BlockedFold({
  count,
  onShow,
}: {
  count: number;
  onShow: () => void;
}) {
  const t = useT(blocks);
  return (
    <p className="lr-blocked-fold">
      <span>{t("folded", { count })}</span>
      {" · "}
      <button type="button" className="lr-blocked-fold__show" onClick={onShow}>
        {t("folded.show")}
      </button>
    </p>
  );
}
