// Wire shapes of `/api/dms` (see `backend/api/src/dms`).

import type { AvatarFrameFields, PersonNameStyle } from "../auth/types.ts";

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
  /** The emoji before it (GEL-111), absent or `null` alike. */
  status_emoji?: string | null;
} & PersonNameStyle &
  AvatarFrameFields;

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
  /** The viewer may call here now (GEL-322): no request, no block, a peer
   *  who can take a call. A v0.31 server sends none, and has no calls
   *  (remove in v0.33). */
  callable?: boolean;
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

/** A member of a group conversation (GEL-311), the viewer included. */
export type GroupMember = {
  id: string;
  /** Empty for a deleted account. */
  name: string;
  avatar_url: string | null;
  /** When they were (last) added: they read what was written from then on. */
  joined_at: string;
  /** The account was deleted. Absent otherwise. */
  deleted?: boolean;
} & PersonNameStyle &
  AvatarFrameFields;

/** A conversation of up to ten friends without a server (GEL-311). */
export type Group = {
  id: string;
  kind: "group";
  created_at: string;
  /** Absent while it has none: then it shows its members' names. */
  name?: string;
  /** The current members, the viewer included, by when they joined. */
  members: GroupMember[];
  /** As for a DM. */
  callable?: boolean;
  /** As for a DM. */
  last_message?: LastMessage;
  /** As for a DM: a group can be pinned but not closed, only left. */
  pinned_at?: string;
};

/** A row of the DM list: a 1:1 DM or a group, told apart by `kind`. */
export type Conversation = DirectMessage | Group;

/** Members a group may have, the creator included: `MAX_MEMBERS` on the
 *  server. Creating one picks two to nine others. */
export const GROUP_MEMBER_LIMIT = 10;

/** Characters a group's name may have, as the server counts them. */
export const GROUP_NAME_MAX = 50;

/** A server both people are on, as a message request names it. */
export type SharedServer = { id: string; name: string };

/** A row of `GET /api/dms/requests`: what the recipient needs to decide
 *  (GEL-318). */
export type MessageRequest = DirectMessage & {
  /** The first message of the request that is still there, absent when
   *  every one was deleted. */
  first_message?: LastMessage;
  /** At most two of the servers both are on, by name. */
  shared_servers: SharedServer[];
  /** How many servers both are on, those named included. */
  shared_server_count: number;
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
