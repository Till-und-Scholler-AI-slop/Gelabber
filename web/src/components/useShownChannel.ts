import { useEffect, useRef, type RefObject } from "react";

import { useUserId } from "../auth/scope.ts";
import {
  collapsedIn,
  toggleCategory,
  useCollapsedCategories,
} from "../servers/collapsedCategories.ts";
import {
  endShowInList,
  shownInList,
  useNewInList,
} from "../servers/newChannel.ts";
import { categoryHolding } from "../servers/rows.ts";
import type { ServerDetail } from "../servers/types.ts";
import type { SidebarRow } from "./voiceRows.ts";

/**
 * Shows the voice channel just created in the channel list (GEL-178): opens
 * its category, scrolls to its row and focuses it.
 */
export function useShownChannel(
  server: ServerDetail,
  rows: readonly SidebarRow[],
  list: RefObject<HTMLElement | null>,
  scrollToRow: (index: number) => void,
): void {
  const userId = useUserId();
  const wanted = useNewInList((s) => s.wanted);
  const scrolledTo = useRef<string | null>(null);

  // After every render: the row comes with the server's answer, the opened
  // category or the scrolling, and a closed drawer has no room for it.
  useEffect(() => {
    if (wanted === null) {
      scrolledTo.current = null;
      return;
    }
    if (!list.current?.clientHeight) return;
    const index = rows.findIndex(
      (row) => row.kind === "channel" && row.channel.id === wanted,
    );
    if (index < 0) {
      const category = categoryHolding(server, wanted);
      const folded = collapsedIn(
        useCollapsedCategories.getState(),
        userId,
        server.id,
      );
      if (category && folded.includes(category))
        toggleCategory(userId, server.id, category, server.categories);
      return;
    }
    if (scrolledTo.current !== wanted) {
      scrolledTo.current = wanted;
      scrollToRow(index);
    }
    const link = list.current.querySelector<HTMLElement>(
      `[data-index="${index}"] [data-row-item]`,
    );
    if (!link) return;
    link.focus({ preventScroll: true });
    // A dialog opened meanwhile keeps the focus.
    if (document.activeElement === link) shownInList(wanted);
    else endShowInList();
  });
}
