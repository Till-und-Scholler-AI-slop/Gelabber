import { useMemo } from "react";
import { useShallow } from "zustand/react/shallow";

import { useSession } from "../auth/session.ts";
import { useBlockedIds } from "../blocks/queries.ts";
import {
  shownTypingStyle,
  typingUserIds,
  useTypingStore,
  type TypingStyle,
} from "../ws/live.ts";

/** Who else types in a channel or DM, and the style to show it in. */
export function useTypists(channelId: string): {
  ids: string[];
  style: TypingStyle;
} {
  const me = useSession((s) => s.user?.id);
  const typing = useTypingStore(
    useShallow((s) => typingUserIds(s.byChannel, channelId, s.now, me)),
  );
  const blocked = useBlockedIds();
  // Someone the user blocks types unseen (#565).
  const ids = useMemo(
    () => typing.filter((id) => !blocked.has(id)),
    [blocked, typing],
  );
  const style = useTypingStore((s) =>
    shownTypingStyle(s.byChannel, channelId, ids),
  );
  return { ids, style };
}
