// Reply quotes of messages by people the user blocks (GEL-316) fold like
// those messages: on servers and in groups, never in a DM. "Anzeigen"
// opens one quote until the channel view is left.

import { createContext, useContext, useMemo, useState } from "react";

import { useBlockedIds } from "./queries.ts";

type QuoteFolds = {
  blocked: ReadonlySet<string>;
  /** Replies whose quote "Anzeigen" opened, by the reply's id. */
  shown: ReadonlySet<string>;
  show: (replyId: string) => void;
};

/** Given by a message pane whose quotes fold; none in a DM. */
export const QuoteFoldContext = createContext<QuoteFolds | null>(null);

/** A pane's folds, kept while it is shown; `null` where nothing folds. */
export function useQuoteFolds(fold: boolean): QuoteFolds | null {
  const blocked = useBlockedIds();
  const [shown, setShown] = useState<ReadonlySet<string>>(() => new Set());
  return useMemo(
    () =>
      fold
        ? {
            blocked,
            shown,
            show: (replyId: string) =>
              setShown((current) => new Set(current).add(replyId)),
          }
        : null,
    [blocked, fold, shown],
  );
}

/**
 * Opens the quote in reply `replyId` of a message by `authorId` while that
 * quote is folded; `null` when it shows.
 */
export function useFoldedQuote(
  replyId: string,
  authorId: string | undefined,
): (() => void) | null {
  const folds = useContext(QuoteFoldContext);
  if (
    !folds ||
    authorId === undefined ||
    !folds.blocked.has(authorId) ||
    folds.shown.has(replyId)
  )
    return null;
  return () => folds.show(replyId);
}
