// The messages the account saved for later (GEL-120, protocol-rest-auth
// §6.3c), each with an optional reminder. Only the account reads them.

import { api } from "../api/client.ts";
import { absentOr, flag, record, text, textOrNull } from "../api/shapes.ts";
import type { Check } from "../api/shapes.ts";
import { isMessage, malformed, whole, wholeRows } from "../api/wire.ts";
import type { Message, MessageAuthor } from "../messages/types.ts";

/** A bookmark without its message. */
export type Mark = {
  message_id: string;
  remind_at: string | null;
  /** The reminder went out and is not done yet. */
  due: boolean;
};

/** A saved message as the account reads it now, and where it is. */
export type Saved = {
  message: Message;
  /** With both names `null` for a direct message and a group. */
  server_id: string | null;
  server_name: string | null;
  channel_name: string | null;
  /** As `Channel.starter_key`, beside the stored name. */
  channel_starter_key?: string | null;
  /** The forum of a post (GEL-272), whose title is `channel_name`. */
  forum_name?: string | null;
  forum_id?: string | null;
  /** A group's `channel_name` is its name, empty while it has none. */
  channel_kind: "text" | "voice" | "post" | "dm" | "group";
  /** The other person of a direct message. */
  peer: MessageAuthor | null;
};

export type Bookmark = Mark & {
  created_at: string;
  /** `null`: deleted, or the account no longer sees it. */
  saved: Saved | null;
};

const isMark: Check<Mark> = (value): value is Mark =>
  record(value) &&
  text(value.message_id) &&
  textOrNull(value.remind_at) &&
  flag(value.due);

const isPeer = (value: unknown): boolean =>
  value === null ||
  (record(value) &&
    text(value.id) &&
    text(value.name) &&
    textOrNull(value.avatar_url) &&
    absentOr(value.deleted, flag));

const isSaved = (value: unknown): boolean =>
  record(value) &&
  isMessage(value.message) &&
  isPeer(value.peer) &&
  absentOr(value.channel_starter_key, textOrNull) &&
  (value.channel_kind === "dm" || value.channel_kind === "group"
    ? value.server_id === null
    : (value.channel_kind === "text" ||
        value.channel_kind === "voice" ||
        value.channel_kind === "post") &&
      absentOr(value.forum_name, textOrNull) &&
      absentOr(value.forum_id, textOrNull) &&
      text(value.server_id) &&
      text(value.server_name) &&
      text(value.channel_name));

const isBookmark: Check<Bookmark> = (value): value is Bookmark =>
  record(value) &&
  text(value.created_at) &&
  (value.saved === null || isSaved(value.saved)) &&
  isMark(value);

const PATH = "/me/bookmarks";
const one = (value: unknown) => whole(value, isMark, "bookmark");

/** Which messages are saved, the newest bookmark first. */
export async function listMarks(signal?: AbortSignal): Promise<Mark[]> {
  const answer = await api<unknown>(`${PATH}/marks`, { signal });
  if (!record(answer)) throw malformed("bookmark marks", answer);
  return wholeRows(answer.marks, isMark, "bookmark");
}

/** The bookmarks with their messages, the newest first. */
export async function listBookmarks(signal?: AbortSignal): Promise<Bookmark[]> {
  const answer = await api<unknown>(PATH, { signal });
  if (!record(answer)) throw malformed("bookmark list", answer);
  return wholeRows(answer.bookmarks, isBookmark, "bookmark");
}

/** Saves the message. One saved already keeps its place in the list, and
 * without `remindAt` its reminder. */
export const saveBookmark = (messageId: string, remindAt?: Date) =>
  api<unknown>(`${PATH}/${messageId}`, {
    method: "PUT",
    body: remindAt ? { remind_at: remindAt.toISOString() } : {},
  }).then(one);

/** Another time for the reminder, or `null`: done, the bookmark stays. */
export const setReminder = (messageId: string, remindAt: Date | null) =>
  api<unknown>(`${PATH}/${messageId}`, {
    method: "PATCH",
    body: { remind_at: remindAt?.toISOString() ?? null },
  }).then(one);

export const removeBookmark = (messageId: string) =>
  api<null>(`${PATH}/${messageId}`, { method: "DELETE" });
