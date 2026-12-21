// Wire shapes of `/api/dms` (see `backend/api/src/dms`).

export type DmPeer = {
  id: string;
  /** Empty for a deleted account. */
  name: string;
  avatar_url: string | null;
  /** The account was deleted (GEL-291): the DM stays readable and takes
   * nothing new. Absent otherwise. */
  deleted?: boolean;
  /** Their status text from the profile card (GEL-279). Absent when none
   *  is set, when the viewer blocks the peer and for a deleted account. */
  status_text?: string;
};

/** A 1:1 DM as the signed-in user sees it. `peer` is the other person. */
export type DirectMessage = {
  id: string;
  kind: "dm";
  created_at: string;
  peer: DmPeer;
  /** Set while the DM is a message request (#563); absent once accepted. */
  request?: DmRequest;
  /** The signed-in user blocks the peer (#565): unblock to write. A peer
   *  who blocks the signed-in user is not told (#619): nothing marks it. */
  blocked?: boolean;
  /** The newest message the viewer can read here (GEL-279), absent when
   *  there is none. The list is ordered by its `created_at`, newest first. */
  last_message?: LastMessage;
  /** While the viewer has it pinned (GEL-282): pinned DMs lead the list,
   *  the most recently pinned first (queries.ts `inListOrder`). */
  pinned_at?: string;
  /** While the viewer has it closed (GEL-282). Only a DM read by id says
   *  so: the list leaves closed ones out, and `POST /api/dms` reopens. */
  closed_at?: string;
};

/** A server both people are on, as a message request names it. */
export type SharedServer = { id: string; name: string };

/** A row of `GET /api/dms/requests`: what the recipient needs to decide
 *  (GEL-318). A v0.27 server sends none of the three (remove in v0.29). */
export type MessageRequest = DirectMessage & {
  /** The first message of the request that is still there, absent when
   *  every one was deleted. */
  first_message?: LastMessage;
  /** At most two of the servers both are on, by name. */
  shared_servers?: SharedServer[];
  /** How many servers both are on, those named included. */
  shared_server_count?: number;
};

/** What a message is besides its text. One that is several is the first
 *  of: system, poll, voice, gif, image, file, forward, text. */
export type LastMessageKind =
  "system" | "poll" | "voice" | "gif" | "image" | "file" | "forward" | "text";

/** A conversation's newest message, as its row in the list shows it. */
export type LastMessage = {
  id: string;
  author_id: string;
  /** One line, cut like a reply's excerpt (`replyExcerpt`): inline marks
   *  and tokens kept, spoilers masked. Empty for a file, a GIF or a voice
   *  message alone; a poll's question; a line of the server in plain text. */
  excerpt: string;
  kind: LastMessageKind;
  created_at: string;
};

/**
 * A pending message request. `incoming`: the peer started it and waits for
 * an answer. Otherwise the signed-in user sent it and may write `remaining`
 * more text-only messages until it is accepted.
 */
export type DmRequest = {
  incoming: boolean;
  remaining: number;
};

/** Messages a request may carry until it is accepted: `MAX_MESSAGES` in
 *  `backend/api/src/dms/request.rs`. */
export const REQUEST_MESSAGE_LIMIT = 3;
