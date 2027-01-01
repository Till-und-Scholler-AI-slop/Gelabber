// The posts the app has loaded: one per page of a post, and the lists of the
// open forum. Gateway frames say only which post changed (`useForumBridge`).
import {
  queryOptions,
  useInfiniteQuery,
  useQuery,
  useQueryClient,
  type InfiniteData,
  type QueryClient,
} from "@tanstack/react-query";
import { useEffect } from "react";

import { ApiError } from "../api/client.ts";
import {
  scopeGeneration,
  stampHolds,
  takeStamp,
  useUserId,
  type ScopeStamp,
} from "../auth/scope.ts";
import { sideViewKeys } from "../messages/sideViews.ts";
import {
  readKey,
  useReadState,
  type ReadState,
} from "../messages/readState.ts";
import type { ServerDetail } from "../servers/types.ts";
import { getGateway } from "../ws/client.ts";
import type { PostFrame } from "../ws/protocol.ts";
import * as remote from "./api.ts";
import {
  endOf,
  withoutPost,
  withPost,
  type LoadedPage,
  type PostView,
} from "./pages.ts";
import type { NewPost, PostCard, PostPatch } from "./types.ts";
import { type TagChanges } from "./tagDrafts.ts";
import { notifyError } from "../components/toasts.ts";
import { translate } from "../i18n/catalog.ts";
import { forums } from "../i18n/catalogs/forums.ts";
import { serverKeys } from "../servers/queries.ts";

export const postKeys = {
  all: ({ userId, generation }: ScopeStamp) =>
    ["user", userId, generation, "posts"] as const,
  card: (stamp: ScopeStamp, postId: string) =>
    [...postKeys.all(stamp), "card", postId] as const,
  cards: (stamp: ScopeStamp) => [...postKeys.all(stamp), "card"] as const,
  lists: (stamp: ScopeStamp, forumId: string) =>
    [...postKeys.all(stamp), "list", forumId] as const,
  list: (stamp: ScopeStamp, forumId: string, view: PostView) =>
    [...postKeys.lists(stamp, forumId), view] as const,
};

type Pages = InfiniteData<LoadedPage, string | undefined>;

export function useForumPosts(forumId: string, view: PostView) {
  const stamp = { userId: useUserId(), generation: scopeGeneration() };
  return useInfiniteQuery({
    queryKey: postKeys.list(stamp, forumId, view),
    queryFn: async ({ pageParam, signal }): Promise<LoadedPage> => {
      const page = await remote.listPosts(
        forumId,
        { ...view, before: pageParam },
        signal,
      );
      return { ...page, end: endOf(page.posts, view.sort) };
    },
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (page) => page.next,
    enabled: Boolean(stamp.userId),
    // `po` frames come only while the forum is open.
    refetchOnMount: "always",
    retry: false,
  });
}

/** The posts in the loaded lists, one in several of them more than once. */
const listedCards = (client: QueryClient, stamp: ScopeStamp): PostCard[] =>
  client
    .getQueriesData<Pages>({ queryKey: [...postKeys.all(stamp), "list"] })
    .flatMap(([, data]) => data?.pages ?? [])
    .flatMap((page) => [...page.pinned, ...page.posts]);

const listedPost = (client: QueryClient, stamp: ScopeStamp, postId: string) =>
  listedCards(client, stamp).find((post) => post.id === postId);

const postQuery = (stamp: ScopeStamp, postId: string) =>
  queryOptions({
    queryKey: postKeys.card(stamp, postId),
    queryFn: ({ signal }) => remote.getPost(postId, signal),
  });

export function usePost(postId: string, enabled: boolean) {
  const client = useQueryClient();
  const stamp = { userId: useUserId(), generation: scopeGeneration() };
  return useQuery({
    ...postQuery(stamp, postId),
    enabled: enabled && Boolean(stamp.userId),
    // Opened from its card, a post shows at once.
    initialData: () => listedPost(client, stamp, postId),
    initialDataUpdatedAt: 0,
    refetchOnMount: "always",
    retry: false,
  });
}

/** The post as loaded, outside a component. */
export const cachedPost = (
  client: QueryClient,
  stamp: ScopeStamp,
  postId: string,
) => client.getQueryData<PostCard>(postKeys.card(stamp, postId));

/** The row the channel list selects for the conversation `id`: an open post's
 * is its forum's. */
export function useListedChannelId(
  server: ServerDetail | undefined,
  id: string | undefined,
): string | undefined {
  const stamp = { userId: useUserId(), generation: scopeGeneration() };
  // Read by the post's page; this only looks.
  const { data: post } = useQuery({
    ...postQuery(stamp, id ?? ""),
    enabled: false,
  });
  const { data: rows } = useReadState();
  if (id === undefined || server?.channels.some((row) => row.id === id))
    return id;
  return (
    post?.forum_id ?? rows?.find((row) => row.channel_id === id)?.forum_id ?? id
  );
}

const viewOf = (queryKey: readonly unknown[]) => queryKey.at(-1) as PostView;

function changeLists(
  client: QueryClient,
  stamp: ScopeStamp,
  forumId: string,
  change: (pages: LoadedPage[], view: PostView) => LoadedPage[],
): void {
  for (const query of client
    .getQueryCache()
    .findAll({ queryKey: postKeys.lists(stamp, forumId) })) {
    const put = () =>
      client.setQueryData<Pages>(
        query.queryKey,
        (data) =>
          data && {
            ...data,
            pages: change(data.pages, viewOf(query.queryKey)),
          },
        { updatedAt: query.state.dataUpdatedAt },
      );
    put();
    // A page that is loading comes with the others as they were before.
    query.promise?.then(put, () => {});
  }
}

/** The post as the server just answered it, wherever it shows. */
export function applyPost(
  client: QueryClient,
  stamp: ScopeStamp,
  post: PostCard,
): void {
  if (!stampHolds(stamp)) return;
  client.setQueryData(postKeys.card(stamp, post.id), post);
  changeLists(client, stamp, post.forum_id, (pages, view) =>
    withPost(pages, post, view),
  );
}

export function dropPost(
  client: QueryClient,
  stamp: ScopeStamp,
  { id, forum_id }: Pick<PostCard, "id" | "forum_id">,
): void {
  if (!stampHolds(stamp)) return;
  changeLists(client, stamp, forum_id, (pages) => withoutPost(pages, id));
  for (const queryKey of sideViewKeys(stamp, id))
    void client.invalidateQueries({ queryKey });
}

/** The posts of a server that something is cached of: no channel list has
 * them. A followed one may have a history without its card. */
export function knownPosts(
  client: QueryClient,
  stamp: ScopeStamp,
  serverId: string,
): string[] {
  const rows = client.getQueryData<ReadState[]>(readKey(stamp)) ?? [];
  const cards = client
    .getQueriesData<PostCard>({ queryKey: postKeys.cards(stamp) })
    .flatMap(([, post]) => post ?? []);
  const ids = [
    ...[...cards, ...listedCards(client, stamp)]
      .filter((post) => post.server_id === serverId)
      .map((post) => post.id),
    ...rows
      .filter((row) => row.forum_id && row.server_id === serverId)
      .map((row) => row.channel_id),
  ];
  return [...new Set(ids)];
}

/** The account of `authorId` was deleted: a post others replied to stays,
 * without its first message and the name of who wrote it. */
export function dropPostAuthor(
  client: QueryClient,
  stamp: ScopeStamp,
  serverId: string,
  authorId: string,
): void {
  for (const id of knownPosts(client, stamp, serverId)) {
    const post = cachedPost(client, stamp, id) ?? listedPost(client, stamp, id);
    if (post?.author.id === authorId)
      applyPost(client, stamp, {
        ...post,
        author: { ...post.author, avatar_url: null, deleted: true },
        first_message_id: null,
        excerpt: null,
        files: 0,
        media: undefined,
      });
  }
}

const POST_QUIET_MS = 250;
/** From this many changed posts on the list is read again as a whole. */
const POSTS_AT_ONCE = 5;

/** Follows the `po` frames of the open forum or post into the cache; those of
 * other followed posts, which change nothing that shows, are left. `fp` and a
 * gap in the connection, which no `po` fills, read again what shows. */
export function attachPosts(
  client: QueryClient,
  stamp: ScopeStamp,
  gateway: Pick<
    ReturnType<typeof getGateway>,
    "onPost" | "onAccount" | "onFresh" | "onCaughtUp" | "onGap" | "onResync"
  >,
): () => void {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const changed = new Map<string, string>();
  const again = (queryKey: readonly unknown[]) =>
    void client.invalidateQueries({ queryKey });
  const shows = ([id, forumId]: [string, string]) =>
    [postKeys.card(stamp, id), postKeys.lists(stamp, forumId)].some(
      (queryKey) =>
        client.getQueryCache().find({ queryKey, exact: false, type: "active" }),
    );
  const read = async (id: string, forumId: string) => {
    const key = postKeys.card(stamp, id);
    // An answer from before the change must not be the last one.
    await client.cancelQueries({ queryKey: key, exact: true });
    try {
      const post = await client.fetchQuery({
        queryKey: key,
        queryFn: ({ signal }) => remote.getPost(id, signal),
        staleTime: 0,
        retry: false,
      });
      applyPost(client, stamp, post);
    } catch (error) {
      if (error instanceof ApiError && error.code === "not_found")
        dropPost(client, stamp, { id, forum_id: forumId });
    }
  };
  const flush = () => {
    timer = undefined;
    const posts = [...changed].filter(shows);
    changed.clear();
    if (!stampHolds(stamp)) return;
    if (posts.length < POSTS_AT_ONCE) {
      for (const [id, forumId] of posts) void read(id, forumId);
      return;
    }
    for (const forumId of new Set(posts.map(([, forumId]) => forumId)))
      again(postKeys.lists(stamp, forumId));
    for (const [id] of posts) again(postKeys.card(stamp, id));
  };
  const onPost = (frame: PostFrame) => {
    if (!stampHolds(stamp)) return;
    if (frame.x) {
      changed.delete(frame.p);
      dropPost(client, stamp, { id: frame.p, forum_id: frame.c });
      return;
    }
    changed.set(frame.p, frame.c);
    timer ??= setTimeout(flush, POST_QUIET_MS);
  };
  const all = () => again(postKeys.all(stamp));
  const stops = [
    gateway.onPost(onPost),
    gateway.onAccount((frame) => {
      if (frame.op === "fp") again(postKeys.cards(stamp));
    }),
    // The first subscribe races the read that left with it.
    gateway.onFresh(({ c }) => {
      if (!c) return;
      again(postKeys.lists(stamp, c));
      again(postKeys.card(stamp, c));
    }),
    gateway.onCaughtUp(all),
    gateway.onGap(all),
    gateway.onResync(all),
  ];
  return () => {
    clearTimeout(timer);
    for (const stop of stops) stop();
  };
}

/** Mounted once per signed-in account. */
export function useForumBridge(): void {
  const client = useQueryClient();
  const userId = useUserId();
  const generation = scopeGeneration();
  useEffect(() => {
    if (!userId) return;
    return attachPosts(client, { userId, generation }, getGateway());
  }, [client, userId, generation]);
}

/** Whether the server refused a post for a tag that is no longer the
 * forum's. */
export const isTagGone = (error: unknown): boolean =>
  error instanceof ApiError && error.fields.tag_ids === "invalid";

/** `sent`, and when it is refused for a deleted tag the forum's tags as they
 * are now: the dialogs leave out what is not among them, so the next try goes
 * through. */
async function withKnownTags<T>(
  client: QueryClient,
  stamp: ScopeStamp | undefined,
  serverId: string,
  sent: Promise<T>,
): Promise<T> {
  try {
    return await sent;
  } catch (error) {
    if (stamp && isTagGone(error))
      await client.invalidateQueries({
        queryKey: serverKeys.detail(stamp.userId, stamp.generation, serverId),
        exact: true,
      });
    throw error;
  }
}

/** What the reader and moderators do with a post; each rejects as the server
 * refused it. */
export function usePostActions(post: PostCard) {
  const client = useQueryClient();
  const change = async (patch: PostPatch) => {
    const stamp = takeStamp();
    const next = await withKnownTags(
      client,
      stamp,
      post.server_id,
      remote.updatePost(post.id, patch),
    );
    if (stamp) applyPost(client, stamp, next);
  };
  return {
    change,
    follow: async (follow: boolean) => {
      const stamp = takeStamp();
      await remote.followPost(post.id, follow);
      if (!stamp) return;
      const now = cachedPost(client, stamp, post.id) ?? post;
      applyPost(client, stamp, { ...now, following: follow });
    },
    remove: async () => {
      const stamp = takeStamp();
      await remote.deletePost(post.id);
      if (stamp) dropPost(client, stamp, post);
    },
  };
}

/** Publishes a post and puts it where it shows. */
export function useCreatePost(serverId: string, forumId: string) {
  const client = useQueryClient();
  return async (input: NewPost) => {
    const stamp = takeStamp();
    const created = await withKnownTags(
      client,
      stamp,
      serverId,
      remote.createPost(forumId, input),
    );
    if (stamp) applyPost(client, stamp, created.post);
    return created;
  };
}

/** A tag someone else deleted meanwhile needs no change any more. */
async function unlessGone(change: Promise<unknown>): Promise<void> {
  try {
    await change;
  } catch (error) {
    if (!(error instanceof ApiError && error.code === "not_found")) throw error;
  }
}

/** Sends what changed of a forum's tags, one after the other. The dialog is
 * closed by then: a failure shows its own toast. */
export function useSaveTags() {
  const client = useQueryClient();
  return async (
    serverId: string,
    forumId: string,
    { remove, update, create }: TagChanges,
  ) => {
    const stamp = takeStamp();
    try {
      for (const id of remove) await unlessGone(remote.deleteTag(id));
      for (const { id, patch } of update)
        await unlessGone(remote.updateTag(id, patch));
      for (const tag of create) await remote.createTag(forumId, tag);
    } catch (error) {
      if (stampHolds(stamp)) {
        const failed = translate(forums, "tags.notSaved");
        // Someone else made it meanwhile.
        if (error instanceof ApiError && error.fields.name === "taken")
          notifyError(new Error(translate(forums, "tags.nameTaken")), failed);
        else notifyError(error, failed);
      }
    }
    if (!stampHolds(stamp)) return;
    void client.invalidateQueries({
      queryKey: serverKeys.detail(stamp.userId, stamp.generation, serverId),
      exact: true,
    });
    void client.invalidateQueries({ queryKey: postKeys.all(stamp) });
  };
}
