// The loaded pages of a forum's list, and where a changed post goes in them.
import type { PostCard, PostPage, PostSort } from "./types.ts";

export type PostView = {
  sort: PostSort;
  tags: readonly string[];
  /** A media channel, which lists only posts that still have a file. */
  gallery?: boolean;
};

/** A page as it was read. */
export type LoadedPage = PostPage & {
  /** When its last post was (`endOf`): the next page goes on there, wherever
   * that post is now. */
  end: number | undefined;
};

const at = (post: PostCard, sort: PostSort) =>
  Date.parse(sort === "newest" ? post.created_at : post.last_activity_at);

export function endOf(
  posts: readonly PostCard[],
  sort: PostSort,
): number | undefined {
  const last = posts.at(-1);
  return last && at(last, sort);
}

const fits = (post: PostCard, { tags, gallery }: PostView) =>
  (!gallery || Boolean(post.media?.length)) &&
  (tags.length === 0 || post.tag_ids.some((id) => tags.includes(id)));

/** `pages` without the post. */
export function withoutPost(
  pages: readonly LoadedPage[],
  postId: string,
): LoadedPage[] {
  const keep = (post: PostCard) => post.id !== postId;
  return pages.map((page) => ({
    ...page,
    pinned: page.pinned.filter(keep),
    posts: page.posts.filter(keep),
  }));
}

/** `pages` with the post as it is now, in its place: a reply moves it up, a
 * pin to the top. One that belongs below what is loaded comes with its page. */
export function withPost(
  pages: readonly LoadedPage[],
  post: PostCard,
  view: PostView,
): LoadedPage[] {
  const { sort } = view;
  const pinned = pages[0]?.pinned.findIndex((row) => row.id === post.id) ?? -1;
  const [first, ...rest] = withoutPost(pages, post.id);
  if (!first) return [];
  if (!fits(post, view)) return [first, ...rest];
  if (post.pinned)
    return [
      {
        ...first,
        pinned: first.pinned.toSpliced(Math.max(0, pinned), 0, post),
      },
      ...rest,
    ];
  const listed = [first, ...rest];
  const time = at(post, sort);
  const last = listed.at(-1);
  /** Whether what follows the loaded pages is older than the post. */
  const loaded =
    last?.next === undefined || (last.end !== undefined && time >= last.end);
  for (const [index, page] of listed.entries()) {
    const older = page.posts.findIndex((row) => at(row, sort) < time);
    const place =
      older >= 0
        ? older
        : index === listed.length - 1 && loaded
          ? page.posts.length
          : -1;
    if (place >= 0)
      return listed.with(index, {
        ...page,
        posts: page.posts.toSpliced(place, 0, post),
      });
  }
  return listed;
}

/** The posts of all pages, each once: one that moved up while an older page
 * loaded is in two. */
export function listedPosts(pages: readonly PostPage[]): {
  pinned: PostCard[];
  posts: PostCard[];
} {
  const seen = new Set<string>();
  const once = (post: PostCard) =>
    !seen.has(post.id) && Boolean(seen.add(post.id));
  return {
    pinned: pages.flatMap((page) => page.pinned).filter(once),
    posts: pages.flatMap((page) => page.posts).filter(once),
  };
}
