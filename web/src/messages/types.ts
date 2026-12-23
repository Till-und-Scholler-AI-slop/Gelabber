// Wire shapes of `/api/channels/{id}/messages` and `/api/messages/{id}`.

import { maskSpoilers } from "./markdown.ts";

export type MessageAuthor = {
  id: string;
  /** Empty for a deleted account. */
  name: string;
  avatar_url: string | null;
  /** The account was deleted (GEL-291); absent otherwise. */
  deleted?: boolean;
  /** A bot (GEL-292); absent for a person. */
  bot?: boolean;
  /** A webhook (GEL-337), also `bot`: another service posted this, `name` is
   * what the message goes by. Nobody's account, so nothing opens for it. */
  webhook?: boolean;
};

/** What the sender's client says of a voice message (GEL-309). */
export type Voice = {
  /** 1 to 600 000. */
  duration_ms: number;
  /** Base64 of 64 to 128 bytes, each the loudness of an equal part. */
  waveform: string;
};

export type Attachment = {
  id: string;
  filename: string;
  content_type: string;
  size: number;
  /** Pictures (#574): the size as shown, known before the bytes load. */
  width?: number;
  height?: number;
  /** Shown while the picture loads; version 1 is a colour `#rrggbb`. */
  placeholder?: string;
  placeholder_version?: number;
  /** More than one frame (GIF, APNG, animated WebP). */
  animated?: boolean;
  /** `?size=400|800` answer with a thumbnail. */
  thumbnail?: boolean;
  /** Alt text the uploader wrote (#575), 1–1000 characters. */
  description?: string;
  /** A voice message; absent on every other file. */
  voice?: Voice;
  /** Covered until clicked (GEL-112). */
  spoiler?: boolean;
  /** Client-only: local object URL while the PUT is still in flight. */
  preview_url?: string;
  /** Client-only: where this file of an unsent message stands. */
  upload?: "waiting" | "uploading" | "done";
  /** Client-only: share of the file sent so far, 0..1, while uploading. */
  progress?: number;
};

export type Message = {
  id: string;
  /** Durable database revision; an unsent message has none yet. */
  revision?: number;
  /** Immutable server INSERT order; an unsent message has none yet. */
  created_order?: number;
  channel_id: string;
  author: MessageAuthor;
  content: string;
  created_at: string;
  edited_at: string | null;
  attachments: Attachment[];
  reactions: Reaction[];
  /** A GIF, shown below the text if there is any; never with attachments. */
  gif?: Gif | null;
  /** Users the message mentions, as the server resolved them (mentions.ts). */
  mentions: string[];
  /** `@everyone`: every member is mentioned. */
  mention_everyone: boolean;
  /** The roles the message mentioned with effect (GEL-107), whose holders
   * are in `mentions`. A server before v0.19 sends none. */
  mention_roles?: string[];
  /** The message this one answers; absent when it answers none. */
  reply?: Reply | null;
  /** A poll, its question in `content` (GEL-90). */
  poll?: Poll;
  /** A line the server wrote itself (GEL-90); `content` says it for a client
   *  that does not know its `kind`. */
  system?: SystemMessage;
  /** Sent on from another conversation (GEL-151): `content` and the files are
   *  copies of the original's, and nobody edits them. */
  forward?: Forward;
  /** Link previews (#254), added by an edit event after sending. */
  previews?: LinkPreview[];
  /** The sender's attempt id, echoed by the create response and its live
   *  event only (#355): the uuid of the `tmp:` row the message replaces. */
  nonce?: string;
  /** The send and edit answers only: the mentions an instance cap left out
   *  (GEL-154), `named` past the first 100 and `everyone` past its window. */
  dropped_mentions?: string[];
  /** An edit's answer and event only (GEL-217): the people of a server
   *  channel the edit mentions for the first time. They hear of it as of a
   *  new message that mentions them. */
  mentioned_now?: string[];
};

export type PollAnswer = { text: string; votes: number };

export type Poll = {
  answers: PollAnswer[];
  multiple: boolean;
  /** People who voted, whatever number of answers each chose. */
  voters: number;
  ends_at: string;
  /** When it ended; null while it runs. */
  ended_at: string | null;
  /** The answers the reader chose, by index. Absent from an event that goes
   *  to everyone: what is known stays (`newerMessage`). */
  mine?: number[];
  /** Client-only: the revision `mine` is from, once a newer message without
   *  one took it over. */
  mine_at?: number;
};

export type SystemMessage = {
  kind: string;
  /** Plain texts, by the kind's own names (`system.ts`). */
  params: Record<string, unknown>;
};

/** What a forwarded message says about its original. */
export type Forward = {
  /** When the original was written. */
  created_at: string;
  /** Where it is, or was: it may be deleted since. Only for a reader who sees
   *  that conversation; a direct message has neither server nor name. */
  origin?: {
    server_id?: string;
    channel_id: string;
    channel_name?: string;
    channel_starter_key?: string;
    /** The forum of a post (GEL-272), whose title is `channel_name`. */
    forum_name?: string;
    /** Whose content notice (GEL-264) the title waits for. */
    forum_id?: string;
    message_id: string;
  };
};

/** The forward part, whole or left out, as {@link asReply}. One with a broken
 *  origin shows as if the reader did not see it. */
export function asForward(value: unknown): Forward | null {
  if (value === null || typeof value !== "object") return null;
  const { created_at, origin } = value as Partial<Forward>;
  if (typeof created_at !== "string") return null;
  const text = (v: unknown) => (typeof v === "string" ? v : undefined);
  return origin &&
    typeof origin === "object" &&
    typeof origin.channel_id === "string" &&
    typeof origin.message_id === "string"
    ? {
        created_at,
        origin: {
          server_id: text(origin.server_id),
          channel_id: origin.channel_id,
          channel_name: text(origin.channel_name),
          channel_starter_key: text(origin.channel_starter_key),
          forum_name: text(origin.forum_name),
          forum_id: text(origin.forum_id),
          message_id: origin.message_id,
        },
      }
    : { created_at };
}

/** Preview of an answered message. A deleted original is only
 *  `{ id, deleted: true }`. */
export type Reply = {
  id: string;
  deleted: boolean;
  /** The original is from before the reader joined, and they may not read
   *  older history (GEL-607). The server also says `deleted`. */
  unavailable?: boolean;
  /** `deleted`: the author's account was deleted (GEL-291). */
  author?: Pick<MessageAuthor, "id" | "name" | "deleted" | "bot" | "webhook">;
  excerpt?: string;
  has_attachment?: boolean;
  /** The original is a voice message of this length. */
  voice_ms?: number;
  has_gif?: boolean;
  /** `excerpt` is a poll's question, plain text (GEL-90). */
  has_poll?: boolean;
  /** The original says that its author joined the server (GEL-138). */
  joined?: boolean;
};

/** Characters of the original the server puts in `excerpt`. */
export const REPLY_EXCERPT_MAX = 100;

/** Same rule as the server (`replies::excerpt`): one line, spoilers
 *  hidden, cut after REPLY_EXCERPT_MAX without splitting a mention token. */
export function replyExcerpt(content: string): string {
  const line = oneLine(maskSpoilers(content));
  let cut = Array.from(line).slice(0, REPLY_EXCERPT_MAX).join("");
  if (cut === line) return line;
  const token = cut.lastIndexOf("<@");
  if (token >= 0 && !cut.slice(token).includes(">")) cut = cut.slice(0, token);
  return `${cut}…`;
}

const oneLine = (content: string) =>
  content.split(/\s+/).filter(Boolean).join(" ");

/** The same for text without markup, a poll's question or the server's own
 *  line: nothing in it is a spoiler or a mention. */
function plainExcerpt(content: string): string {
  const line = oneLine(content);
  const cut = Array.from(line).slice(0, REPLY_EXCERPT_MAX).join("");
  return cut === line ? line : `${cut}…`;
}

/** `message` on one line, as the server excerpts it for a reply and the
 *  DM list. */
export function lineExcerpt(
  message: Pick<Message, "content" | "poll" | "system">,
): string {
  return (message.poll || message.system ? plainExcerpt : replyExcerpt)(
    message.content,
  );
}

/** The preview of a message that is there: its author is known. */
export type AnsweredMessage = Reply & Required<Pick<Reply, "author">>;

/** An author as a reply names them: what is not true is left out. */
const replyAuthor = (
  author: NonNullable<Reply["author"]>,
): NonNullable<Reply["author"]> => ({
  id: author.id,
  name: author.name,
  ...(author.deleted === true && { deleted: true }),
  ...(author.bot === true && { bot: true }),
  ...(author.webhook === true && { webhook: true }),
});

/** The preview a reply to `original` shows before the server answers. */
export function replyTo(original: Message): AnsweredMessage {
  return {
    id: original.id,
    deleted: false,
    author: replyAuthor(original.author),
    excerpt: lineExcerpt(original),
    has_attachment: original.attachments.length > 0,
    voice_ms: original.attachments[0]?.voice?.duration_ms,
    has_gif: Boolean(original.gif),
    ...(original.poll ? { has_poll: true } : {}),
    ...(original.system?.kind === "member_joined" ? { joined: true } : {}),
  };
}

/** The reply part, whole or left out: the shape checks of `api/wire.ts` take
 *  a message without looking at its optional parts. */
export function asReply(value: unknown): Reply | null {
  if (value === null || typeof value !== "object") return null;
  const reply = value as Partial<Reply>;
  if (typeof reply.id !== "string") return null;
  if (reply.deleted === true)
    return reply.unavailable === true
      ? { id: reply.id, deleted: true, unavailable: true }
      : { id: reply.id, deleted: true };
  const author =
    reply.author &&
    typeof reply.author.id === "string" &&
    typeof reply.author.name === "string"
      ? replyAuthor(reply.author)
      : undefined;
  return {
    id: reply.id,
    deleted: false,
    author,
    excerpt: typeof reply.excerpt === "string" ? reply.excerpt : "",
    has_attachment: reply.has_attachment === true,
    voice_ms: typeof reply.voice_ms === "number" ? reply.voice_ms : undefined,
    has_gif: reply.has_gif === true,
    ...(reply.has_poll === true ? { has_poll: true } : {}),
    ...(reply.joined === true ? { joined: true } : {}),
  };
}

/** A link preview as the API stores it. Text is the page's plain text;
 *  the image loads from the API (`/api/previews/…`), never from the site. */
export type LinkPreview = {
  url: string;
  /** What the link answered with (GEL-159). Absent: a page card. A picture
   *  is the image alone; a video or audio file plays from its own host. */
  kind?: "image" | "video" | "audio";
  title?: string;
  description?: string;
  site_name?: string;
  image?: PreviewImage;
  /** The page's images after `image`, at most three (GEL-124). */
  more_images?: PreviewImage[];
  /** Who wrote the page, as one line. */
  author?: string;
  /** The day the page gives, `YYYY-MM-DD`, without a time zone. */
  published_on?: string;
  /** The page's colour, `#rrggbb`. */
  theme_color?: string;
  youtube_id?: string;
  /** Its link stands in a spoiler (GEL-112). */
  spoiler?: boolean;
};

/** `animated`: more than one frame (GIF, animated WebP). */
export type PreviewImage = {
  url: string;
  width: number;
  height: number;
  animated?: boolean;
};

const MORE_IMAGES_MAX = 3;

function asPreviewImage(value: unknown): PreviewImage | undefined {
  const wire = value as Record<string, unknown> | null | undefined;
  return wire &&
    typeof wire.url === "string" &&
    wire.url.startsWith("/api/previews/") &&
    typeof wire.width === "number" &&
    typeof wire.height === "number" &&
    wire.width > 0 &&
    wire.height > 0
    ? {
        url: wire.url,
        width: wire.width,
        height: wire.height,
        ...(wire.animated === true ? { animated: true } : {}),
      }
    : undefined;
}

const PREVIEW_KINDS: ReadonlySet<unknown> = new Set([
  "image",
  "video",
  "audio",
]);

const YOUTUBE_ID = /^[A-Za-z0-9_-]{11}$/;
const DAY = /^\d{4}-\d{2}-\d{2}$/;
const HEX_COLOR = /^#[0-9a-f]{6}$/;

/** Previews from the wire, whole or dropped (the shape checks of `api/wire.ts`
 *  leave optional parts to this): only http(s) pages, API images and
 *  YouTube ids are kept. */
export function asPreviewList(value: unknown): LinkPreview[] {
  if (!Array.isArray(value)) return [];
  const text = (v: unknown) => (typeof v === "string" && v ? v : undefined);
  const out: LinkPreview[] = [];
  for (const raw of value as unknown[]) {
    if (raw === null || typeof raw !== "object") continue;
    const p = raw as Record<string, unknown>;
    if (typeof p.url !== "string" || !/^https?:\/\//i.test(p.url)) continue;
    const youtube = text(p.youtube_id);
    // An unknown kind reads as a page: a newer server's card still shows.
    const kind = PREVIEW_KINDS.has(p.kind)
      ? (p.kind as LinkPreview["kind"])
      : undefined;
    const image = asPreviewImage(p.image);
    const more = (Array.isArray(p.more_images) ? p.more_images : [])
      .slice(0, MORE_IMAGES_MAX)
      .map(asPreviewImage)
      .filter((one) => one !== undefined);
    const day = text(p.published_on);
    const color = text(p.theme_color);
    // A picture preview is its picture: without one there is nothing to
    // show, and the address stays as it is.
    if (kind === "image" && !image) continue;
    out.push({
      url: p.url,
      ...(kind ? { kind } : {}),
      title: text(p.title),
      description: text(p.description),
      site_name: text(p.site_name),
      image,
      ...(more.length > 0 ? { more_images: more } : {}),
      author: text(p.author),
      published_on:
        day && DAY.test(day) && !Number.isNaN(Date.parse(day))
          ? day
          : undefined,
      theme_color: color && HEX_COLOR.test(color) ? color : undefined,
      youtube_id: youtube && YOUTUBE_ID.test(youtube) ? youtube : undefined,
      ...(p.spoiler === true ? { spoiler: true } : {}),
    });
  }
  return out;
}

/** One GIF from the server's Klipy relay. URLs are Klipy's; load them
 *  only through `gifMediaUrl`. */
export type Gif = {
  provider: string;
  slug: string;
  title: string;
  width: number;
  height: number;
  /** Animated WebP (or GIF). */
  url: string;
  /** First frame, shown instead of the animation for reduced motion. */
  still: string | null;
};

/** A GIF must be whole, or the message shows none: the shape checks of
 *  `api/wire.ts` leave optional parts to this. */
export function asGif(value: unknown): Gif | null {
  if (value === null || typeof value !== "object") return null;
  const gif = value as Partial<Gif>;
  if (
    typeof gif.slug !== "string" ||
    typeof gif.url !== "string" ||
    typeof gif.width !== "number" ||
    typeof gif.height !== "number" ||
    gif.width <= 0 ||
    gif.height <= 0
  )
    return null;
  return {
    provider: typeof gif.provider === "string" ? gif.provider : "klipy",
    slug: gif.slug,
    title: typeof gif.title === "string" ? gif.title : "",
    width: gif.width,
    height: gif.height,
    url: gif.url,
    still: typeof gif.still === "string" ? gif.still : null,
  };
}

export type Reaction = { emoji: string; user_ids: string[] };

export type MessagePage = {
  /** Oldest → newest within the page. */
  messages: Message[];
  has_more: boolean;
  /** `{created_at}|{id}` of the oldest row when this page arrived — kept
   *  after optimistic deletes so `has_more` can still page. */
  older?: string;
};

/** One of the account's recent mentions (`GET /api/me/mentions`, GEL-221),
 * with where it was: the server and channel names as the server knows
 * them; a direct message and a group (GEL-311) have neither. */
export type Mention = {
  message: Message;
  server_id: string | null;
  server_name: string | null;
  channel_name: string | null;
  /** As `Channel.starter_key`, beside the stored name. */
  channel_starter_key?: string | null;
  /** The forum of a post (GEL-272), whose title is `channel_name`. */
  forum_name?: string | null;
  forum_id?: string | null;
  channel_kind: "text" | "voice" | "post" | "dm" | "group";
};

/** A page of mentions, newest first. `next`: the `before` of the page
 *  after it, the oldest row's order; none at the end. */
export type MentionPage = { mentions: Mention[]; next: number | null };

export type ListMessagesParams = {
  before?: string;
  after?: string;
  limit?: number;
};

export type PresignRequest = {
  filename: string;
  content_type: string;
  size: number;
  voice?: Voice;
};

export type PresignResponse = {
  id: string;
  upload_url: string;
  headers: Record<string, string>;
  expires_in: number;
  attachment: Attachment;
};
