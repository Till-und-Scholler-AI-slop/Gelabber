import {
  useInfiniteQuery,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";

import {
  scopeGeneration,
  stampHolds,
  takeStamp,
  useUserId,
} from "../auth/scope.ts";
import type { Gif } from "../messages/types.ts";
import {
  baseSlug,
  dropGif,
  favouriteOf,
  gifFavourites,
  gifPage,
  gifStatus,
  keepGif,
  type GifFavourites,
} from "./api.ts";

/** Whether the server relays GIFs. Fixed per deployment; a failed check
 *  hides the button rather than retrying. */
export function useGifStatus() {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    queryKey: ["user", userId, generation, "gifs", "status"],
    queryFn: ({ signal }) => gifStatus(signal),
    enabled: userId.length > 0,
    staleTime: Infinity,
    retry: false,
  });
}

/** Trending for an empty query, else search. Pages in the provider's order. */
export function useGifFeed(query: string, enabled: boolean) {
  const userId = useUserId();
  const generation = scopeGeneration();
  const q = query.trim();
  return useInfiniteQuery({
    queryKey: ["user", userId, generation, "gifs", "feed", q],
    queryFn: ({ pageParam, signal }) => gifPage(q, pageParam, signal),
    initialPageParam: 1,
    getNextPageParam: (page) => page.next_page ?? undefined,
    enabled: enabled && userId.length > 0,
    staleTime: 60_000,
    retry: false,
  });
}

const favouritesKey = (userId: string, generation: number) =>
  ["user", userId, generation, "gifs", "favourites"] as const;

/** The account's favourite GIFs; off where the server relays no GIFs. */
export function useGifFavourites() {
  const userId = useUserId();
  const generation = scopeGeneration();
  const on = useGifStatus().data?.enabled === true;
  const { data } = useQuery({
    queryKey: favouritesKey(userId, generation),
    queryFn: ({ signal }) => gifFavourites(signal),
    enabled: on && userId.length > 0,
    // A star set on another device shows with the next look at the page.
    staleTime: 60_000,
    refetchOnWindowFocus: true,
    retry: false,
  });
  return {
    /** Read: a star shown before that could be wrong. */
    ready: on && data !== undefined,
    gifs: data?.gifs ?? [],
    full: data !== undefined && data.gifs.length >= data.max,
  };
}

const STAR_KEY = ["gifs", "star"] as const;

/** Keeps a GIF or drops a favourite. The list changes at once; the requests
 *  go one after another, and the last one reads the list as the server has
 *  it, also when one failed. */
export function useStarGif(onFailed: (error: unknown) => void) {
  const client = useQueryClient();
  return useMutation({
    mutationKey: STAR_KEY,
    scope: { id: STAR_KEY.join(":") },
    mutationFn: async ({ gif, keep }: { gif: Gif; keep: boolean }) => {
      if (keep) await keepGif(gif.slug);
      else await dropGif(gif.slug);
    },
    onMutate: async ({ gif, keep }) => {
      const stamp = takeStamp();
      if (!stamp) return undefined;
      const queryKey = favouritesKey(stamp.userId, stamp.generation);
      await client.cancelQueries({ queryKey });
      client.setQueryData<GifFavourites>(queryKey, (list) => {
        if (!list) return list;
        if (!keep)
          return {
            ...list,
            gifs: list.gifs.filter((kept) => kept.slug !== gif.slug),
          };
        return favouriteOf(list.gifs, gif)
          ? list
          : {
              ...list,
              gifs: [{ ...gif, slug: baseSlug(gif.slug) }, ...list.gifs],
            };
      });
      return { ...stamp, queryKey };
    },
    onError: onFailed,
    onSettled: (_data, _error, _input, context) => {
      if (!stampHolds(context)) return;
      if (client.isMutating({ mutationKey: STAR_KEY }) > 1) return;
      return client.invalidateQueries({ queryKey: context.queryKey });
    },
  });
}
