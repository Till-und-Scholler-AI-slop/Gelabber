// The account's scheduled messages (GEL-96, protocol-rest-auth §6.3a): text
// and files written now, which the server sends at `send_at`.

import { api } from "../api/client.ts";
import {
  absentOr,
  flag,
  listOf,
  record,
  text,
  textOrNull,
} from "../api/shapes.ts";
import type { Check } from "../api/shapes.ts";
import { isAttachment, malformed, whole, wholeRows } from "../api/wire.ts";
import type { Attachment, MessageAuthor } from "../messages/types.ts";

export type ScheduledTarget =
  | {
      kind: "channel";
      /** `null`: the account no longer sees the channel. */
      server_id: string | null;
      server_name: string;
      channel_name: string;
      /** As `Channel.starter_key`, beside the stored name. */
      channel_starter_key?: string | null;
      /** The forum of a post (GEL-272), whose title is `channel_name`. */
      forum_name?: string | null;
      forum_id?: string | null;
    }
  /** `null`: the conversation is gone. */
  | { kind: "dm"; peer: MessageAuthor | null }
  /** A group (GEL-311). `name` is absent while it has none, and once the
   *  author is no longer a member. A group that is gone reads as a `dm`
   *  with no peer. */
  | { kind: "group"; name?: string | null };

export type Scheduled = {
  id: string;
  /** `null`: the conversation was deleted. */
  channel_id: string | null;
  target: ScheduledTarget;
  content: string;
  attachments: Attachment[];
  reply_to: string | null;
  send_at: string;
  created_at: string;
  /** Why it could not be sent; newer servers may say more than is known. */
  failure: string | null;
};

const isTarget = (value: unknown): boolean =>
  record(value) &&
  (value.kind === "channel"
    ? textOrNull(value.server_id) &&
      text(value.server_name) &&
      text(value.channel_name) &&
      absentOr(value.channel_starter_key, textOrNull) &&
      absentOr(value.forum_name, textOrNull) &&
      absentOr(value.forum_id, textOrNull)
    : value.kind === "group"
      ? absentOr(value.name, textOrNull)
      : value.kind === "dm" &&
        (value.peer === null ||
          (record(value.peer) &&
            text(value.peer.id) &&
            text(value.peer.name) &&
            absentOr(value.peer.deleted, flag))));

const isScheduled: Check<Scheduled> = (value): value is Scheduled =>
  record(value) &&
  text(value.id) &&
  textOrNull(value.channel_id) &&
  isTarget(value.target) &&
  text(value.content) &&
  listOf(value.attachments, isAttachment) &&
  textOrNull(value.reply_to) &&
  text(value.send_at) &&
  text(value.created_at) &&
  textOrNull(value.failure);

const one = (value: unknown) => whole(value, isScheduled, "scheduled message");

/** Every scheduled message of the account, by time. */
export async function listScheduled(
  signal?: AbortSignal,
): Promise<Scheduled[]> {
  const answer = await api<unknown>("/me/scheduled", { signal });
  if (!record(answer)) throw malformed("scheduled list", answer);
  return wholeRows(answer.messages, isScheduled, "scheduled message");
}

export const createScheduled = (body: {
  channel_id: string;
  send_at: string;
  content: string;
  attachment_ids: string[];
  attachment_descriptions: Record<string, string>;
  attachment_spoilers: Record<string, true>;
  reply_to?: string;
  reply_mention?: boolean;
}) => api<unknown>("/me/scheduled", { method: "POST", body }).then(one);

/** A new time also lets a failed message wait again. */
export const updateScheduled = (
  id: string,
  body: { content: string } | { send_at: string },
) => api<unknown>(`/me/scheduled/${id}`, { method: "PATCH", body }).then(one);

export const deleteScheduled = (id: string) =>
  api<null>(`/me/scheduled/${id}`, { method: "DELETE" });

/** The message arrives in its conversation like any new one. */
export const sendScheduled = (id: string) =>
  api<unknown>(`/me/scheduled/${id}/send`, { method: "POST" });
