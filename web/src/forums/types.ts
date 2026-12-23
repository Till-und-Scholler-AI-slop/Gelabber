// Forum channels (GEL-272): their tags and posts. A post is a conversation of
// its own: its messages are read and written with the post's id as channel id.

import type { Attachment, MessageAuthor } from "../messages/types.ts";

export type ForumTag = { id: string; name: string; emoji: string | null };

/** `reply_count` stops here: this many or more. */
export const REPLY_COUNT_CAP = 1000;
export const POST_TITLE_MAX = 100;
export const FORUM_TAGS_MAX = 20;
export const TAG_NAME_MAX = 32;

/** A post in its forum's list. */
export type PostCard = {
  id: string;
  server_id: string;
  forum_id: string;
  /** Empty for a post of a media channel without one. */
  title: string;
  author: MessageAuthor;
  created_at: string;
  last_activity_at: string;
  /** `null` once the first message was deleted, as `excerpt`. */
  first_message_id: string | null;
  /** The start of the first message, in wire form. */
  excerpt: string | null;
  /** How many files the first message has. */
  files: number;
  tag_ids: string[];
  /** Up to `REPLY_COUNT_CAP`. */
  reply_count: number;
  pinned: boolean;
  /** Takes no new replies. */
  closed: boolean;
  /** The reader follows it: replies count as unread and notify. */
  following: boolean;
  unread_count: number;
  /** The files of the first message, in a media channel only (GEL-276);
   * missing without any. */
  media?: Attachment[];
};

/** A page of a forum's posts; `pinned` comes with the first one only. */
export type PostPage = { pinned: PostCard[]; posts: PostCard[]; next?: string };

export type PostSort = "activity" | "newest";

export type NewPost = {
  title: string;
  content: string;
  tag_ids: string[];
  attachment_ids: string[];
  attachment_descriptions: Record<string, string>;
  attachment_spoilers: Record<string, true>;
  /** The same for each try: a retry answers with the post it made. */
  nonce: string;
};

export type PostPatch = {
  title?: string;
  tag_ids?: string[];
  pinned?: boolean;
  closed?: boolean;
};

/** Where a message found in a post was written. */
export type PostPlace = { forum_id: string; title: string };
