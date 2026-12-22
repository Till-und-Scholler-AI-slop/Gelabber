// Fixed-height strip. Appearing/disappearing names stay inside this box
// so the message list above does not relayout.

import { useMemo } from "react";

import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import type { Member } from "../servers/types.ts";
import { TYPING_BAR_PX, formatTyping } from "../ws/live.ts";
import { TypingDots } from "./TypingDots.tsx";
import { useTypists } from "./useTypists.ts";
import { useShownPerson } from "../people/shownPerson.ts";

export function TypingBar({
  channelId,
  members,
}: {
  channelId: string;
  members: readonly Pick<Member, "user_id" | "name">[];
}) {
  const t = useT(chat);
  const { ids, style } = useTypists(channelId);
  // As the viewer sees them here (GEL-313, GEL-91).
  const shown = useShownPerson();
  const names = useMemo(() => {
    const lookup = new Map(
      members.map((m) => [
        m.user_id,
        shown({ id: m.user_id, name: m.name }).name,
      ]),
    );
    return ids.map((id) => lookup.get(id) ?? t("typing.someone"));
  }, [ids, members, t, shown]);

  return (
    <div
      data-testid="typing-bar"
      aria-live="polite"
      className="lr-typing-bar"
      style={{ height: TYPING_BAR_PX }}
    >
      {names.length > 0 ? <TypingDots style={style} /> : null}
      <span className="truncate">{formatTyping(names)}</span>
    </div>
  );
}
