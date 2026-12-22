// The server directory "Entdecken" (v0.10): what `/api/directory…` and the
// listing and join-request routes of a server answer.

import type { Measure } from "../components/measure.ts";

/** One of the backend's fixed languages (`directory/languages.rs`). The
 * name is its endonym, the same in every interface language. */
export type DirectoryLanguage = {
  code: string;
  name: string;
  /** Listings the caller can see in this language. */
  listings: number;
};

/** One of the backend's fixed topics (GEL-168); `topicName` names it. */
export type DirectoryTopic = {
  key: string;
  /** Listings the caller can see on this topic. */
  listings: number;
};

/** `GET /api/directory`. Off, `languages` and `topics` are empty. */
export type DirectoryStatus = {
  enabled: boolean;
  languages: DirectoryLanguage[];
  topics: DirectoryTopic[];
};

export type JoinMode = "open" | "request";

/** The caller's own request: `declined` only while its cooldown lasts. */
export type RequestState = "pending" | "declined";

/** A listed server as anyone signed in sees it: no owner, no channels. */
export type Listing = {
  server_id: string;
  name: string;
  icon_url: string | null;
  description: string;
  language: string;
  topic: string;
  member_count: number;
  join_mode: JoinMode;
  /** What the server asks who wants to join (GEL-150), `null` for nothing. */
  request_prompt: string | null;
  /** A request needs a message. */
  message_required: boolean;
  /** The caller is a member already. */
  member: boolean;
  request: RequestState | null;
  /** While `request` is `declined`: when the caller may ask again. */
  retry_at: string | null;
};

/** `GET /api/users/me/join-requests` (GEL-150): one of the caller's own
 * requests, the newest first, whether or not the server is still listed. */
export type OwnJoinRequest = {
  server_id: string;
  name: string;
  icon_url: string | null;
  state: RequestState;
  created_at: string;
  /** While `state` is `declined`: when the caller may ask again. */
  retry_at: string | null;
};

/** `GET /api/directory/listings`: 30 at a time, `next_offset` null on the
 * last page. */
export type ListingPage = {
  listings: Listing[];
  next_offset: number | null;
};

export type ListingQuery = {
  q?: string;
  language?: string;
  topic?: string;
};

/** `GET`/`PUT /api/servers/{id}/listing`: the owner's form. */
export type ListingSettings = {
  listed: boolean;
  description: string;
  /** `null` until the form was saved once. */
  language: string | null;
  /** `null` until a server that was never listed picks one. */
  topic: string | null;
  join_mode: JoinMode;
  /** The operator took the server out of the directory. */
  delisted: boolean;
  /** Why, until when and whom to ask, while `delisted` (GEL-176); `null`
   * for members without `manage_server`. */
  delisting: Measure | null;
  listed_at: string | null;
  /** The server tag (GEL-98), `null` for none. Absent from a v0.28 server,
   * which has none to set (remove in v0.30). */
  tag?: string | null;
  tag_emoji?: string | null;
  /** The question to who wants to join (GEL-150), `null` for none. */
  request_prompt: string | null;
  message_required: boolean;
};

export type ListingSettingsInput = {
  listed: boolean;
  description: string;
  language: string;
  /** "" for none, which only an unlisted server may have. */
  topic: string;
  join_mode: JoinMode;
  /** Left out, the tag stays as it is; "" takes it away. */
  tag?: string;
  tag_emoji?: string;
  /** Left out, both stay as they are; "" takes the question away. */
  request_prompt?: string;
  message_required?: boolean;
};

/** A pending request in a server's queue. */
export type JoinRequest = {
  user_id: string;
  name: string;
  avatar_url: string | null;
  message: string;
  created_at: string;
  /** The invite link it came through (GEL-153), `null` from the directory;
   * `by` is `null` once the inviter's account is gone. Absent from a v0.29
   * server (remove in v0.31). */
  invite?: { code: string; by: { id: string; name: string } | null } | null;
};

type JoinPerson = { id: string; name: string; avatar_url: string | null };

/** An answered request (GEL-146), kept for 30 days without its message. */
export type JoinDecision = {
  id: number;
  user: JoinPerson;
  decision: "accepted" | "declined";
  /** Who answered; `null` once that account is gone. */
  by: JoinPerson | null;
  decided_at: string;
};

/** `GET /api/servers/{id}/join-requests/history`: the newest first, 50 at a
 * time; `next` is the `before` of the next page, `null` on the last. */
export type JoinHistoryPage = {
  entries: JoinDecision[];
  next: number | null;
};
