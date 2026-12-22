import type { MouseEvent } from "react";

import { useT } from "../i18n/catalog.ts";
import { members } from "../i18n/catalogs/members.ts";
import { openListingCard } from "../people/requests.ts";
import type { ServerTag } from "../people/serverTag.ts";
import "./serverTagChip.css";

/**
 * A server tag after a name (GEL-98). A click opens the server's listing
 * card. `inside` a row that is a button itself, as in the member list, it
 * is no button of its own: the row's label names the tag, and the keyboard
 * reaches it on the profile card.
 */
export function ServerTagChip({
  tag,
  inside = false,
  tabIndex,
  onOpen,
}: {
  tag: ServerTag;
  inside?: boolean;
  tabIndex?: number;
  /** Before the listing card opens, such as closing the dialog it is on. */
  onOpen?: (() => void) | undefined;
}) {
  const t = useT(members);
  const open = (event: MouseEvent) => {
    event.stopPropagation();
    onOpen?.();
    openListingCard(tag.server_id);
  };
  const face = (
    <>
      {tag.emoji ? <span aria-hidden="true">{tag.emoji}</span> : null}
      <span>{tag.text}</span>
    </>
  );
  const title = t("tag.title", { tag: tag.text });
  return inside ? (
    <span className="server-tag" title={title} onClick={open}>
      {face}
    </span>
  ) : (
    <button
      type="button"
      className="server-tag"
      aria-label={title}
      title={title}
      tabIndex={tabIndex}
      onClick={open}
    >
      {face}
    </button>
  );
}
