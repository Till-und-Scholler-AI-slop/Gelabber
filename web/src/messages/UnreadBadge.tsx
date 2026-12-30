import { useState } from "react";

import { Badge as Pill } from "../components/ui/Badge.tsx";
import { useCurrentLocale } from "../i18n/locale.ts";
import { badgeSeen } from "./badgeEntrance.ts";
import { unreadLabel } from "./notifyLevel.ts";
import { useReadState } from "./readState.ts";
import { useBadge, type BadgeScope } from "./useBadge.ts";

/** An accent number for mentions and direct messages, a dot for other unread
 * messages (notifyLevel.ts). Lists that mark unread rows themselves pass
 * `showDot={false}`: the dot is then only read out. */
export function UnreadBadge({
  id,
  rail = false,
  showDot = true,
  spoken = false,
  mention = false,
  plus = 0,
  className,
  ...scope
}: BadgeScope & {
  id?: string;
  rail?: boolean;
  showDot?: boolean;
  /** Only read out: the tile shows something that matters more. */
  spoken?: boolean;
  /** A server's text channel: its number counts mentions, so it shows
   * "@" before it (GEL-69, GEL-213). */
  mention?: boolean;
  /** Added to the number shown, not to its label: the DM button's pending
   * requests (GEL-242), which the caller says itself. */
  plus?: number;
  className?: string;
}) {
  const { count, dot } = useBadge(scope);
  // unreadLabel speaks the interface's language: a switch redraws it.
  useCurrentLocale();
  // A badge that appears while the list is on screen scales in once.
  const loaded = useReadState().data !== undefined;
  const number = count + plus;
  const shown = number > 0 || dot;
  const [seen, setSeen] = useState(() => badgeSeen(null, loaded, shown));
  if (seen.loaded !== loaded || seen.shown !== shown)
    setSeen(badgeSeen(seen, loaded, shown));
  const fresh = seen.fresh ? "is-fresh" : undefined;
  if (number > 0 && !spoken) {
    const label = unreadLabel({ count, dot });
    return (
      <Pill
        tone="count"
        className={[
          rail ? "unread-count unread-count--rail" : "unread-count",
          fresh,
          className,
        ]
          .filter(Boolean)
          .join(" ")}
        // A named, non-live element: rail links reference it as their
        // description, while a live region would announce every count change.
        // Nothing unread, only `plus`: the caller's own text says it.
        {...(label
          ? { id, role: "img", "aria-label": label }
          : { "aria-hidden": true })}
      >
        {`${mention ? "@ " : ""}${number > 99 ? "99+" : number}`}
      </Pill>
    );
  }
  if (!shown) return null;
  if (spoken || !showDot)
    return (
      <span id={id} className="sr-only">
        {unreadLabel({ count, dot })}
      </span>
    );
  return (
    <span
      className={["unread-dot", fresh, className].filter(Boolean).join(" ")}
      id={id}
      role="img"
      aria-label={unreadLabel({ count, dot }) ?? undefined}
    />
  );
}
