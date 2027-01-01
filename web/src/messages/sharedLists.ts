// What a conversation shared (GEL-148): its pictures and videos, its other
// files and its links, the newest message first, page by page.

import {
  useInfiniteQuery,
  useQueryClient,
  type QueryClient,
} from "@tanstack/react-query";
import { useEffect } from "react";

import { api } from "../api/client.ts";
import { isMessage, wholeSharedPage } from "../api/wire.ts";
import { scopeGeneration, useUserId, type ScopeStamp } from "../auth/scope.ts";
import { getGateway, type Gateway } from "../ws/client.ts";
import type { Attachment, MessageAuthor } from "./types.ts";

type Shared = {
  message_id: string;
  author: MessageAuthor;
  /** When the message was sent. */
  created_at: string;
};
export type SharedAttachment = Attachment & Shared;
export type SharedLink = Shared & {
  url: string;
  /** Of the message's preview of it. */
  title?: string;
  /** The message hides it in `||…||`. */
  spoiler?: boolean;
};

/** The lists and their entries. */
export type SharedLists = {
  media: SharedAttachment;
  files: SharedAttachment;
  links: SharedLink;
};
export type SharedKind = keyof SharedLists;

export type SharedPage<T = SharedAttachment | SharedLink> = {
  rows: T[];
  /** Where the next page starts, while there is one; also after a page
   *  without rows. */
  before?: string;
};

export const sharedKey = (
  stamp: ScopeStamp,
  channelId: string,
  kind: SharedKind,
) =>
  ["user", stamp.userId, stamp.generation, "shared", channelId, kind] as const;

function path(channelId: string, kind: SharedKind, before: string | undefined) {
  const params = new URLSearchParams();
  if (kind !== "links") params.set("kind", kind);
  if (before) params.set("before", before);
  const list = kind === "links" ? "links" : "attachments";
  return `/channels/${channelId}/${list}?${params}`;
}

/** The list, read on mount and again when a message changes it. With
 *  `reads` false it only shows what the component above it reads. */
export function useShared<K extends SharedKind>(
  channelId: string,
  kind: K,
  reads = true,
) {
  const client = useQueryClient();
  const userId = useUserId();
  const generation = scopeGeneration();
  useEffect(
    () =>
      reads
        ? attachSharedRefresh(
            client,
            { userId, generation },
            channelId,
            kind,
            getGateway(),
          )
        : undefined,
    [client, userId, generation, channelId, kind, reads],
  );
  return useInfiniteQuery({
    queryKey: sharedKey({ userId, generation }, channelId, kind),
    queryFn: ({ pageParam, signal }) =>
      api<unknown>(path(channelId, kind, pageParam), { signal }).then(
        (page) => wholeSharedPage(page, kind) as SharedPage<SharedLists[K]>,
      ),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (page) => page.before,
    enabled: userId.length > 0,
    refetchOnMount: reads ? "always" : false,
    retry: false,
  });
}

/** Reads the list again when a message may have changed it. */
export function attachSharedRefresh(
  client: QueryClient,
  stamp: ScopeStamp,
  channelId: string,
  kind: SharedKind,
  gateway: Pick<Gateway, "onEvent" | "onGap" | "onCaughtUp" | "onResync">,
): () => void {
  const queryKey = sharedKey(stamp, channelId, kind);
  const refresh = () => void client.invalidateQueries({ queryKey });
  const isListed = (id: string | undefined) =>
    client
      .getQueryData<{ pages: SharedPage[] }>(queryKey)
      ?.pages.some((page) => page.rows.some((row) => row.message_id === id)) ??
    false;
  const off = [
    gateway.onEvent((event) => {
      if (event.c !== channelId) return;
      if (isListed(event.i) || (event.t !== "d" && shares(event.d, kind)))
        refresh();
    }),
    gateway.onGap((gap) => {
      if (gap.c === channelId) refresh();
    }),
    gateway.onCaughtUp(refresh),
    gateway.onResync(refresh),
  ];
  return () => {
    for (const stop of off) stop();
  };
}

/** Whether the message may have an entry in the list. */
function shares(message: unknown, kind: SharedKind): boolean {
  if (!isMessage(message)) return true;
  return kind === "links"
    ? /https?:\/\//i.test(message.content)
    : message.attachments.length > 0;
}
