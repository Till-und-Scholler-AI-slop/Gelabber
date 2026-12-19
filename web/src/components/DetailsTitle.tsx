import { useContext } from "react";

import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { ToggleDetails } from "./messagePaneContext.ts";

/** A conversation's name in its header, which opens what was shared there
 * (GEL-148). Plain text in a header without a message pane: a voice stage. */
export function DetailsTitle({ name }: { name: string }) {
  const t = useT(chat);
  const toggle = useContext(ToggleDetails);
  if (!toggle) return name;
  return (
    <button
      type="button"
      className="lr-details-title"
      title={t("details.title")}
      onClick={(event) => toggle(event.currentTarget)}
    >
      {name}
    </button>
  );
}
