// The stretch of a conversation around its first unread message, read at once
// when the newest page does not reach that far (GEL-1045). It grows both ways
// as the reader scrolls. Once it meets the loaded history, it becomes part of
// that and the list goes on with the history alone.
import {
  useInfiniteQuery,
  useQueryClient,
  type InfiniteData,
  type QueryClient,
} from "@tanstack/react-query";
import { useCallback, useEffect, useMemo } from "react";

import { ApiError } from "../api/client.ts";
import { scopeGeneration, useUserId } from "../auth/scope.ts";
import { listMessages } from "./api.ts";
import { CONTEXT_SIDE, aroundPage } from "./contextPages.ts";
import {
  chronological,
  encodeCursor,
  flattenPages,
  markKey,
  snapshotStart,
  unreadAnchor,
  type ReadMark,
} from "./pages.ts";
import {
  STALE_MS,
  joinHistory,
  messageKeys,
  shareWindow,
  type MessageHistory,
} from "./queries.ts";
import { PAGE_SIZE } from "./rules.ts";
import { messageContext } from "./search.ts";
import type { MessagePage } from "./types.ts";

/** The server counts a conversation's unread messages up to this many. */
export const UNREAD_COUNTED = 100;

/** A page of the window; `newer` is where the page below it begins, `end`
 * that the server had no message there. As in the history, the first page is
 * the newest and `older` pages follow. */
export type WindowPage = MessagePage & { newer: string; end?: boolean };

export type WindowParam =
  { around: ReadMark } | { before: string } | { after: string };

const NIL = "00000000-0000-0000-0000-000000000000";
const MAX = "ffffffff-ffff-ffff-ffff-ffffffffffff";

/** Both sides of the read position by its time, where no message stands for
 * it: deleted since, or never one read. */
async function sidesOf(
  channelId: string,
  mark: ReadMark,
  signal?: AbortSignal,
): Promise<WindowPage> {
  const at = "since" in mark ? `${mark.since}|${NIL}` : `${mark.at}|${mark.id}`;
  const [above, below] = await Promise.all([
    listMessages(channelId, { before: at, limit: CONTEXT_SIDE }, signal),
    listMessages(channelId, { after: at, limit: PAGE_SIZE }, signal),
  ]);
  const messages = [...above.messages, ...below.messages];
  const first = messages[0],
    last = messages.at(-1);
  return {
    messages,
    has_more: above.has_more,
    older: first && encodeCursor(first),
    newer: last ? encodeCursor(last) : at,
  };
}

export async function readWindow(
  channelId: string,
  param: WindowParam,
  signal?: AbortSignal,
): Promise<WindowPage> {
  if ("before" in param) {
    const page = await listMessages(
      channelId,
      { before: param.before, limit: PAGE_SIZE },
      signal,
    );
    const first = page.messages[0],
      last = page.messages.at(-1);
    return {
      ...page,
      older: first && encodeCursor(first),
      newer: last ? encodeCursor(last) : param.before,
    };
  }
  if ("after" in param) {
    const page = await listMessages(
      channelId,
      { after: param.after, limit: PAGE_SIZE },
      signal,
    );
    const first = page.messages[0],
      last = page.messages.at(-1);
    return {
      messages: page.messages,
      has_more: true,
      // Empty, the page above it ends with the row it was asked below.
      older: first
        ? encodeCursor(first)
        : `${param.after.slice(0, param.after.lastIndexOf("|"))}|${MAX}`,
      newer: last ? encodeCursor(last) : param.after,
      end: page.messages.length === 0,
    };
  }
  const mark = param.around;
  if ("since" in mark) return sidesOf(channelId, mark, signal);
  try {
    const context = await messageContext(channelId, mark.id, signal);
    const page = aroundPage(
      context.messages,
      context.target_id,
      context.before,
      context.after,
    );
    return {
      messages: page.messages,
      has_more: page.older !== undefined,
      older: context.before,
      newer: context.after,
    };
  } catch (error) {
    if (!(error instanceof ApiError) || error.code !== "not_found" || !mark.at)
      throw error;
    return sidesOf(channelId, mark, signal);
  }
}

/** Whether the first unread message is more than a page away from what is
 * loaded: `unread` is as far as the server counts. */
export function opensInWindow(
  history: MessageHistory | undefined,
  mark: ReadMark | null,
  unread: number,
): boolean {
  if (!mark || unread < UNREAD_COUNTED) return false;
  const oldest = history?.pages.at(-1);
  if (!history || !oldest) return true;
  return (
    unreadAnchor(flattenPages(history.pages), mark, oldest.has_more).kind ===
    "older"
  );
}

/** Whether the window reaches down to the loaded history: no message can be
 * missing between them. */
export function meets(
  window: readonly WindowPage[],
  history: readonly MessagePage[],
): boolean {
  const oldest = history.at(-1);
  if (!oldest) return false;
  if (!oldest.has_more) return true;
  // Not by its rows: a page also gets empty as its messages are deleted.
  if (window[0]?.end) return true;
  const start = snapshotStart(oldest);
  const last = flattenPages([...window]).at(-1);
  return Boolean(start && last && chronological(start, last) <= 0);
}

/** The window around `mark`; nothing is read while that is null. `history`
 * is what the server answered for the conversation's end, if it did, and
 * `settled` while no read of it runs. */
export function useUnreadWindow(
  channelId: string,
  mark: ReadMark | null,
  history: MessageHistory | undefined,
  settled: boolean,
) {
  const client = useQueryClient();
  const userId = useUserId(),
    generation = scopeGeneration();
  const key = useMemo(
    () => messageKeys.window(userId, generation, channelId, markKey(mark)),
    [userId, generation, channelId, mark],
  );
  const query = useInfiniteQuery({
    queryKey: key,
    queryFn: ({ pageParam, signal }) =>
      readWindow(channelId, pageParam, signal),
    initialPageParam: { around: mark } as WindowParam,
    getNextPageParam: (page): WindowParam | undefined =>
      page.has_more && page.older ? { before: page.older } : undefined,
    getPreviousPageParam: (page): WindowParam => ({ after: page.newer }),
    enabled: mark !== null && userId.length > 0,
    staleTime: STALE_MS,
    structuralSharing: (previous, next) =>
      shareWindow(client, userId, generation, channelId, previous, next),
    retry: false,
    refetchOnWindowFocus: false,
  });
  const pages = mark === null ? undefined : query.data?.pages;
  const items = useMemo(() => pages && flattenPages(pages), [pages]);
  const met = useMemo(
    () => Boolean(pages && history && meets(pages, history.pages)),
    [pages, history],
  );
  const idle = !query.isFetching;
  useEffect(() => {
    if (pages && met && settled && idle)
      joinHistory(client, userId, generation, channelId, pages);
  }, [client, userId, generation, channelId, pages, met, settled, idle]);
  // The next visit opens at the same place: what was read on from there is
  // read again as the reader gets to it, not all at once.
  useEffect(() => () => trimWindow(client, key), [client, key]);
  const { fetchNextPage, fetchPreviousPage } = query;
  const loadOlder = useCallback(() => void fetchNextPage(), [fetchNextPage]);
  const loadNewer = useCallback(
    () => void fetchPreviousPage(),
    [fetchPreviousPage],
  );
  return {
    items,
    /** The history has every row of the window, or there is no window to be
     * had: the list is the history's. */
    over:
      mark !== null &&
      (items
        ? history !== undefined && covers(history, items)
        : query.isError || query.fetchStatus === "paused"),
    hasOlder: !items || query.hasNextPage,
    /** Rows are missing between the window and the history's end. */
    canLoadNewer: items !== undefined && !met,
    loadingOlder: query.isFetchingNextPage,
    fetching: query.isFetching,
    error: query.isFetchNextPageError
      ? ("paging" as const)
      : query.isFetchPreviousPageError
        ? ("newer" as const)
        : query.isError
          ? ("history" as const)
          : null,
    loadOlder,
    loadNewer,
    retry: () => {
      if (query.isFetchNextPageError) loadOlder();
      else if (query.isFetchPreviousPageError) loadNewer();
      else void query.refetch();
    },
  };
}

/** Leaves a window the page around the first unread message. */
function trimWindow(client: QueryClient, queryKey: readonly unknown[]): void {
  const state =
    client.getQueryState<InfiniteData<WindowPage, WindowParam>>(queryKey);
  const data = state?.data;
  const at = data?.pageParams.findIndex((param) => "around" in param) ?? -1;
  if (!data || data.pages.length === 1) return;
  // Read again since (a reconnect), its pages begin elsewhere.
  if (at < 0) return client.removeQueries({ queryKey, exact: true });
  client.setQueryData(
    queryKey,
    { pages: [data.pages[at]!], pageParams: [data.pageParams[at]!] },
    { updatedAt: state!.dataUpdatedAt },
  );
  if (state!.isInvalidated)
    void client.invalidateQueries({
      queryKey,
      exact: true,
      refetchType: "none",
    });
}

/** Whether the history has the window's rows, down from its first one. */
function covers(
  history: MessageHistory,
  items: readonly { id: string }[],
): boolean {
  const first = items[0],
    last = items.at(-1);
  if (!first || !last) return true;
  const has = (id: string) =>
    history.pages.some((page) => page.messages.some((row) => row.id === id));
  return has(first.id) && has(last.id);
}
