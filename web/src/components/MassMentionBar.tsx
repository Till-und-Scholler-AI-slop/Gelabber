import { useId } from "react";

import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import type { Reach } from "../messages/massMention.ts";
import { Button } from "./ui/Button.tsx";
// The bar's look: the page may not have loaded it.
import "./chat.css";

/** "This notifies 40 people.", before an `@everyone` or
 * `@here` goes out (GEL-340) or is scheduled. It has the keyboard: Enter
 * sends. */
export function MassMentionBar({
  reach,
  later = false,
  onSend,
  onEdit,
}: {
  reach: Reach;
  /** It is scheduled, not sent. */
  later?: boolean;
  onSend: () => void;
  onEdit: () => void;
}) {
  const t = useT(chat);
  const textId = useId();
  const { count } = reach;
  return (
    <div
      className="lr-composer-ask"
      onKeyDown={(event) => {
        // The Enter that asked, held down, does not answer.
        if (event.key === "Enter" && event.repeat) event.preventDefault();
        if (event.key !== "Escape") return;
        event.preventDefault();
        onEdit();
      }}
    >
      <p id={textId}>
        {reach.exact
          ? t("composer.notifies", { count })
          : t("composer.notifiesUpTo", { count })}
      </p>
      <Button size="sm" variant="ghost" onClick={onEdit}>
        {t("composer.notifiesEdit")}
      </Button>
      <Button
        size="sm"
        variant="primary"
        autoFocus
        aria-describedby={textId}
        onClick={onSend}
      >
        {later ? t("schedule.confirm") : t("composer.notifiesSend")}
      </Button>
    </div>
  );
}
