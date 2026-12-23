import { api } from "../api/client.ts";
import { record, text, texts } from "../api/shapes.ts";
import { isForumTag, isPostCard, whole, wholePostPage } from "../api/wire.ts";
import type { PostView } from "./pages.ts";
import type {
  ForumTag,
  NewPost,
  PostCard,
  PostPage,
  PostPatch,
  PostPlace,
} from "./types.ts";

const POST_PAGE_SIZE = 25;
const GALLERY_PAGE_SIZE = 50;

const wholePost = (value: unknown): PostCard =>
  whole(value, isPostCard, "post");
const wholeTag = (value: unknown): ForumTag =>
  whole(value, isForumTag, "forum tag");

export function listPosts(
  forumId: string,
  { sort, tags, gallery, before }: PostView & { before?: string },
  signal?: AbortSignal,
): Promise<PostPage> {
  const search = new URLSearchParams({
    sort,
    limit: String(gallery ? GALLERY_PAGE_SIZE : POST_PAGE_SIZE),
  });
  if (tags.length > 0) search.set("tags", tags.join(","));
  if (before) search.set("before", before);
  return api<unknown>(`/channels/${forumId}/posts?${search}`, { signal }).then(
    wholePostPage,
  );
}

export const getPost = (postId: string, signal?: AbortSignal) =>
  api<unknown>(`/posts/${postId}`, { signal }).then(wholePost);

export const createPost = (forumId: string, post: NewPost) =>
  api<unknown>(`/channels/${forumId}/posts`, {
    method: "POST",
    body: post,
  }).then((value) => ({
    post: wholePost(value),
    dropped_mentions:
      record(value) && texts(value.dropped_mentions)
        ? value.dropped_mentions
        : [],
  }));

export const updatePost = (postId: string, patch: PostPatch) =>
  api<unknown>(`/posts/${postId}`, { method: "PATCH", body: patch }).then(
    wholePost,
  );

export const deletePost = (postId: string) =>
  api<null>(`/posts/${postId}`, { method: "DELETE" });

export const followPost = (postId: string, follow: boolean) =>
  api<null>(`/posts/${postId}/follow`, { method: follow ? "PUT" : "DELETE" });

export const createTag = (
  forumId: string,
  tag: { name: string; emoji: string | null },
) =>
  api<unknown>(`/channels/${forumId}/tags`, {
    method: "POST",
    body: tag.emoji ? tag : { name: tag.name },
  }).then(wholeTag);

/** An empty `emoji` takes it away. */
export const updateTag = (
  tagId: string,
  patch: { name?: string; emoji?: string },
) =>
  api<unknown>(`/forum-tags/${tagId}`, { method: "PATCH", body: patch }).then(
    wholeTag,
  );

export const deleteTag = (tagId: string) =>
  api<null>(`/forum-tags/${tagId}`, { method: "DELETE" });

/** Where the hits of a search were written, by post; broken ones are left
 * out. */
export function postPlaces(value: unknown): Record<string, PostPlace> {
  if (!record(value)) return {};
  return Object.fromEntries(
    Object.entries(value).filter(
      (entry): entry is [string, PostPlace] =>
        record(entry[1]) && text(entry[1].forum_id) && text(entry[1].title),
    ),
  );
}
