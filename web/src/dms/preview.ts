// What a conversation's row in the DM list says below the name, and when
// its last message was written (GEL-279).

import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { dms } from "../i18n/catalogs/dms.ts";
import { formatDate, formatTime } from "../i18n/format.ts";
import { plainText } from "../messages/markdown.ts";
import { readableMentions, type MentionMember } from "../messages/mentions.ts";
import { isImageType } from "../messages/rules.ts";
import { pollLine } from "../messages/system.ts";
import { asGif, lineExcerpt, type Message } from "../messages/types.ts";
import { personName } from "../components/personName.ts";
import { statusLine } from "../profile/status.ts";
import type { Conversation, LastMessage, LastMessageKind } from "./types.ts";

/** The row's second line: the last message, the peer's status text, or
 *  nothing. `own`: the viewer wrote it, so "Du: " goes before it. */
export type RowPreview =
  | { kind: "message"; own: boolean; text: string }
  | { kind: "status"; text: string }
  | { kind: "none" };

/** The word for a message without text, by its kind; empty for text, a
 *  line of the server and a kind this client does not know. */
function kindWord(kind: LastMessageKind): string {
  switch (kind) {
    case "image":
      return translate(dms, "preview.image");
    case "file":
      return translate(dms, "preview.file");
    case "gif":
      return translate(dms, "preview.gif");
    case "voice":
      return translate(dms, "preview.voice");
    case "poll":
      return translate(dms, "preview.poll");
    case "forward":
      return translate(dms, "preview.forward");
    default:
      return "";
  }
}

/** The last message on one line as plain text, mentions as `@Name`; the
 *  word for its kind when it has no text. */
function messageLine(
  last: LastMessage,
  members: readonly MentionMember[],
): string {
  // The server's own line is plain text already.
  if (last.kind === "system") return last.excerpt;
  if (last.kind === "poll" && last.excerpt) return pollLine(last.excerpt);
  const text =
    last.excerpt && readableMentions(plainText(last.excerpt), members);
  return text || kindWord(last.kind);
}

/** Whom a mention in `dm` can name: the viewer and the peer, or the
 *  group's members. */
function mentionable(dm: Conversation, viewer: MentionMember): MentionMember[] {
  const others = dm.kind === "dm" ? [dm.peer] : dm.members;
  return [
    viewer,
    ...others
      .filter((person) => person.id !== viewer.id)
      .map((person) => ({ id: person.id, name: personName(person) })),
  ];
}

/** `last`, a message of `dm`, on one line for `viewer`. */
export function previewLine(
  dm: Conversation,
  last: LastMessage,
  viewer: MentionMember,
): string {
  return messageLine(last, mentionable(dm, viewer));
}

/**
 * The second line of `dm`'s row for `viewer`. With `showMessages` (the
 * device's setting) the last message, else, or without one, the peer's
 * status text; a group has none.
 */
export function rowPreview(
  dm: Conversation,
  viewer: MentionMember,
  showMessages: boolean,
): RowPreview {
  const last = showMessages ? dm.last_message : undefined;
  if (last) {
    const text = previewLine(dm, last, viewer);
    if (text)
      return {
        kind: "message",
        own: last.kind !== "system" && last.author_id === viewer.id,
        text,
      };
  }
  const status = dm.kind === "dm" ? statusLine(dm.peer) : undefined;
  return status ? { kind: "status", text: status } : { kind: "none" };
}

const sameDay = (a: Date, b: Date) =>
  a.getFullYear() === b.getFullYear() &&
  a.getMonth() === b.getMonth() &&
  a.getDate() === b.getDate();

/** "14:32" today, "Gestern", "12.11." earlier this year and "12.11.25"
 *  before it ("Yesterday", "12/11", "12/11/25" in English). */
export function lastMessageTime(iso: string, now = new Date()): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "";
  if (sameDay(date, now)) return formatTime(date);
  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  if (sameDay(date, yesterday)) return translate(chat, "day.yesterday");
  return formatDate(date, {
    day: "2-digit",
    month: "2-digit",
    ...(date.getFullYear() === now.getFullYear() ? {} : { year: "2-digit" }),
  });
}

/** What a message is besides its text, the most specific first, as the
 *  server says it. */
function kindOf(message: Message): LastMessageKind {
  if (message.system) return "system";
  if (message.poll) return "poll";
  if (message.attachments.some((file) => file.voice)) return "voice";
  if (asGif(message.gif)) return "gif";
  if (message.attachments.some((file) => isImageType(file.content_type)))
    return "image";
  if (message.attachments.length > 0) return "file";
  if (message.forward) return "forward";
  return "text";
}

/** A message as the row's last one, from what this viewer received of it. */
export function lastMessageOf(message: Message): LastMessage {
  return {
    id: message.id,
    author_id: message.author.id,
    excerpt: lineExcerpt(message),
    kind: kindOf(message),
    created_at: message.created_at,
  };
}
