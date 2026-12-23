// What of an account's cache goes on the device (GEL-339), and what of the
// stored values is fit to be shown again.

import { isMessage, isServer, isServerDetail } from "../api/wire.ts";
import { record, text } from "../api/shapes.ts";
import type { Conversation } from "../dms/types.ts";
import type { ReadState } from "../messages/readState.ts";
import { flattenPages } from "../messages/pages.ts";
import type { Attachment, Message, MessagePage } from "../messages/types.ts";
import type { Server, ServerDetail } from "../servers/types.ts";
import {
  SAVED_MESSAGES_MAX,
  type SavedMessages,
  type Visible,
} from "./store.ts";

/**
 * What the account sees, as the server listed it: the read state has every
 * channel, direct message and group it can read. Not a direct message that
 * is a request or whose peer the account blocks; `dms` are the ones known,
 * and one not among them does not count.
 */
export function visibleTo(
  servers: readonly Server[],
  readState: readonly ReadState[],
  dms: readonly Conversation[],
): Visible {
  const open = new Set(dms.filter(isOpen).map((dm) => dm.id));
  return {
    servers: new Set(servers.filter((s) => !s.blocked).map((s) => s.id)),
    channels: new Set(
      readState
        .filter((row) => row.server_id !== null || open.has(row.channel_id))
        .map((row) => row.channel_id),
    ),
  };
}

/**
 * Whether nothing warns before this channel's content (GEL-738): neither a
 * warning of its own nor an 18+ server, whether the person confirmed them or
 * not. `undefined`: the server's channels do not have it.
 */
export function withoutWarning(
  detail: ServerDetail,
  channelId: string,
): boolean | undefined {
  const channel = detail.channels.find(({ id }) => id === channelId);
  return channel && !detail.adult && !channel.content_warning;
}

/** Whether the device may keep the messages of a conversation: not behind a
 * content warning, nor while it is unknown whether one stands before them. A
 * post has its forum's. */
export function mayKeepMessages(
  row: ReadState,
  servers: readonly Server[],
  detailOf: (serverId: string) => ServerDetail | undefined,
): boolean {
  if (row.server_id === null) return true;
  const detail = detailOf(row.server_id);
  return (
    !row.content_hidden &&
    !servers.some((server) => server.id === row.server_id && server.adult) &&
    detail !== undefined &&
    withoutWarning(detail, row.forum_id ?? row.channel_id) === true
  );
}

const isOpen = (dm: Conversation) =>
  dm.kind === "group" || (!dm.request && !dm.blocked);

/**
 * The newest messages of a history. While the server has not confirmed it
 * (`confirmed` false) rows may be missing in between, so only what is stored
 * already is taken over, with its edits and deletions; `undefined` when
 * nothing is.
 */
export function savedMessages(
  pages: MessagePage[],
  confirmed: boolean,
  before: SavedMessages | undefined,
  blocked: ReadonlySet<string>,
): SavedMessages | undefined {
  if (!confirmed && !before) return undefined;
  const loaded = flattenPages(pages);
  const known = new Set(before?.messages.map((message) => message.id));
  const rows = confirmed
    ? loaded.slice(-SAVED_MESSAGES_MAX)
    : loaded.filter((message) => known.has(message.id));
  return {
    messages: rows
      .filter((message) => !blocked.has(message.author.id))
      .map((message) => storable(message, blocked)),
    has_more: confirmed
      ? loaded.length > rows.length || pages.at(-1)?.has_more === true
      : before!.has_more,
  };
}

/** Without what means something to this page alone, and without the words of
 * someone the account blocks. */
function storable(message: Message, blocked: ReadonlySet<string>): Message {
  const { reply } = message;
  const row = { ...message, attachments: message.attachments.map(metadata) };
  delete row.nonce;
  if (reply?.author && blocked.has(reply.author.id))
    row.reply = { id: reply.id, deleted: true };
  return row;
}

function metadata(attachment: Attachment): Attachment {
  const file = { ...attachment };
  delete file.preview_url;
  delete file.upload;
  delete file.progress;
  return file;
}

/** The conversation list; the newest message only of the ones whose
 * messages are stored too. */
export function savedDms(
  dms: readonly Conversation[],
  stored: { has(id: string): boolean },
  blocked: ReadonlySet<string>,
): Conversation[] {
  return dms.filter(isOpen).map((dm) => {
    const { last_message, ...row } = dm;
    return last_message &&
      stored.has(dm.id) &&
      !blocked.has(last_message.author_id)
      ? { ...row, last_message }
      : row;
  });
}

/** A server with the people its stored messages show, not every member. */
export function savedDetail(
  detail: ServerDetail,
  messages: ReadonlyMap<string, SavedMessages>,
  me: string,
): ServerDetail {
  const people = new Set([me]);
  for (const channel of detail.channels)
    for (const message of messages.get(channel.id)?.messages ?? []) {
      people.add(message.author.id);
      if (message.reply?.author) people.add(message.reply.author.id);
      for (const id of message.mentions) people.add(id);
    }
  return {
    ...detail,
    members: detail.members.filter((member) => people.has(member.user_id)),
    saved: true,
    // What to ask a new member is the server's to say.
    needs_rules: false,
    role_choice: false,
  };
}

export const asServers = (value: unknown): Server[] | undefined =>
  Array.isArray(value) && value.every(isServer) ? value : undefined;

export const asDetail = (value: unknown): ServerDetail | undefined =>
  isServerDetail(value) ? value : undefined;

export const asDms = (value: unknown): Conversation[] | undefined =>
  Array.isArray(value) && value.every(isConversation) ? value : undefined;

const isConversation = (value: unknown): value is Conversation =>
  record(value) &&
  text(value.id) &&
  text(value.created_at) &&
  (value.kind === "group"
    ? Array.isArray(value.members)
    : value.kind === "dm" && record(value.peer) && text(value.peer.id));

export const asMessages = (value: unknown): SavedMessages | undefined =>
  record(value) &&
  Array.isArray(value.messages) &&
  value.messages.every(isMessage) &&
  typeof value.has_more === "boolean"
    ? { messages: value.messages, has_more: value.has_more }
    : undefined;
