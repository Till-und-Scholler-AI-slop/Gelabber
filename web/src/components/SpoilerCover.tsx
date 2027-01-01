import type { MouseEvent, ReactNode } from "react";

import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";

/**
 * The button over a spoiler file or card (GEL-112): it says "Spoiler anzeigen"
 * and nothing of what it covers. What is passed as its content is blurred. Its
 * parent stays when it goes and takes the keyboard focus (tabIndex -1), which
 * would drop to the page otherwise.
 */
export function SpoilerCover({
  className = "lr-attachment-file",
  onReveal,
  children,
  ...button
}: {
  className?: string;
  style?: React.CSSProperties;
  onReveal: () => void;
  children?: ReactNode;
}) {
  const t = useT(chat);
  return (
    <button
      type="button"
      className={`${className} lr-spoiler-cover`}
      aria-label={t("content.showSpoilerLabel")}
      onClick={(event: MouseEvent<HTMLButtonElement>) => {
        event.currentTarget.parentElement?.focus({ preventScroll: true });
        onReveal();
      }}
      {...button}
    >
      {children}
      <span className="lr-spoiler-label">{t("attachment.showSpoiler")}</span>
    </button>
  );
}
