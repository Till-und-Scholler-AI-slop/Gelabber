// The account's bookmarks in the query cache (GEL-120): the marks of the
// message rows and the user panel are read once per signed-in account, the
// list with its messages while it is open. Both are read again on the
// account frame `bm` and after a (re)connect or resync, which may have
// missed one.

import {
  useQuery,
  useQueryClient,
  type QueryClient,
} from "@tanstack/react-query";
import { useEffect } from "react";

import {
  scopeGeneration,
  stampHolds,
  useUserId,
  type ScopeStamp,
} from "../auth/scope.ts";
import { getGateway, type Gateway } from "../ws/client.ts";
import {
  listBookmarks,
  listMarks,
  removeBookmark,
  saveBookmark,
  setReminder,
  type Bookmark,
  type Mark,
} from "./api.ts";

const bookmarksKey = (stamp: ScopeStamp) =>
  ["user", stamp.userId, stamp.generation, "bookmarks"] as const;
export const marksKey = (stamp: ScopeStamp) =>
  [...bookmarksKey(stamp), "marks"] as const;
export const savedKey = (stamp: ScopeStamp) =>
  [...bookmarksKey(stamp), "list"] as const;

const byMessage = (marks: Mark[]): ReadonlyMap<string, Mark> =>
  new Map(marks.map((mark) => [mark.message_id, mark]));

/** `data` has the saved messages by id; until it is there nothing of the
 * bookmarks shows. */
export function useMarks() {
  const userId = useUserId();
  return useQuery({
    queryKey: marksKey({ userId, generation: scopeGeneration() }),
    queryFn: ({ signal }) => listMarks(signal),
    select: byMessage,
    enabled: userId.length > 0,
    staleTime: Infinity,
  });
}

export function useBookmarks() {
  const userId = useUserId();
  return useQuery({
    queryKey: savedKey({ userId, generation: scopeGeneration() }),
    queryFn: ({ signal }) => listBookmarks(signal),
    enabled: userId.length > 0,
    // Access to a saved message can end without a frame.
    refetchOnMount: "always",
  });
}

export type BookmarkChange =
  | { do: "save"; remindAt?: Date }
  | { do: "remind"; remindAt: Date | null }
  | { do: "remove" };

const send = (messageId: string, change: BookmarkChange) => {
  switch (change.do) {
    case "save":
      return saveBookmark(messageId, change.remindAt);
    case "remind":
      return setReminder(messageId, change.remindAt);
    case "remove":
      return removeBookmark(messageId);
  }
};

/** Changes a bookmark and shows it at once here; the account's other
 * clients get the frame. Rejects with why not. */
export async function changeBookmark(
  client: QueryClient,
  stamp: ScopeStamp,
  messageId: string,
  change: BookmarkChange,
): Promise<void> {
  let mark: Mark | null;
  try {
    mark = await send(messageId, change);
  } finally {
    if (stampHolds(stamp))
      void client.invalidateQueries({ queryKey: bookmarksKey(stamp) });
  }
  if (!stampHolds(stamp)) return;
  const others = (row: Mark) => row.message_id !== messageId;
  client.setQueryData<Mark[]>(marksKey(stamp), (rows) =>
    !rows
      ? rows
      : !mark
        ? rows.filter(others)
        : rows.every(others)
          ? [mark, ...rows]
          : rows.map((row) => (others(row) ? row : mark)),
  );
  client.setQueryData<Bookmark[]>(savedKey(stamp), (rows) =>
    rows?.flatMap((row) =>
      others(row) ? [row] : mark ? [{ ...row, ...mark }] : [],
    ),
  );
}

export function attachBookmarksRefresh(
  client: QueryClient,
  stamp: ScopeStamp,
  gateway: Pick<Gateway, "onAccount" | "onReady" | "onResync">,
): () => void {
  const refresh = () =>
    void client.invalidateQueries({ queryKey: bookmarksKey(stamp) });
  const off = [
    gateway.onAccount((frame) => {
      if (frame.op === "bm") refresh();
    }),
    gateway.onReady(refresh),
    gateway.onResync(refresh),
  ];
  return () => {
    for (const stop of off) stop();
  };
}

/** Mounted once in the app shell. */
export function useBookmarksBridge(): void {
  const client = useQueryClient();
  const userId = useUserId();
  const generation = scopeGeneration();
  useEffect(
    () =>
      userId
        ? attachBookmarksRefresh(client, { userId, generation }, getGateway())
        : undefined,
    [client, userId, generation],
  );
}
