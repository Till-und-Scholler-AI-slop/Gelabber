import type { Ref } from "react";

import { SearchIcon } from "./Icons.tsx";
import { isMac, keyNames } from "./shellShortcuts.ts";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";

/** The header's button that opens the look-up; a dot says that something
 * was pinned since. */
export function LookUpButton({
  ref,
  open,
  news = false,
  onClick,
}: {
  ref?: Ref<HTMLButtonElement>;
  open: boolean;
  news?: boolean;
  onClick: () => void;
}) {
  const t = useT(chat);
  return (
    <button
      ref={ref}
      type="button"
      className={`lr-header-icon lr-look-up-toggle${open ? " is-on" : ""}`}
      aria-pressed={open}
      aria-label={t(news ? "details.titleNew" : "details.title")}
      aria-keyshortcuts="Control+F Meta+F Control+Shift+F Meta+Shift+F"
      title={`${t("details.title")} (${keyNames(isMac()).mod} F)` /* i18n-ok */}
      onClick={onClick}
    >
      <SearchIcon size={18} />
      {news ? <span className="unread-dot" aria-hidden="true" /> : null}
    </button>
  );
}
