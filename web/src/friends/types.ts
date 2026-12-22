// Wire shapes of `/api/friends` and `/api/me/friend-code` (see
// `backend/api/src/friends`).

import type { AvatarFrameFields, PersonNameStyle } from "../auth/types.ts";

export type FriendPerson = {
  id: string;
  name: string;
  username: string;
  avatar_url: string | null;
} & PersonNameStyle;

export type Friend = {
  user: FriendPerson;
  since: string;
  /** `o` online, `i` idle, `d` do not disturb; absent when offline or not
   * known. */
  status?: "o" | "i" | "d";
  /** What the friend says of themselves (GEL-285), whatever the presence;
   * absent when they set none. */
  status_text?: string;
  /** The emoji before it (GEL-111). */
  status_emoji?: string | null;
  /** They deactivated the account (GEL-287) and take no new message. */
  deactivated?: true;
  // The avatar's frame (GEL-335) is absent from a v0.28 server
  // (remove in v0.30).
} & AvatarFrameFields;

export type FriendRequest = {
  user: FriendPerson;
  created_at: string;
};

export type FriendList = {
  friends: Friend[];
  incoming: FriendRequest[];
  outgoing: FriendRequest[];
};

/** `pending`: the request waits; `friends`: they had asked already. */
export type SendAnswer = {
  status: "pending" | "friends";
  peer: FriendPerson;
};

/** How the signed-in user stands to someone, for a profile card's button. */
export type Relation = "self" | "friend" | "outgoing" | "incoming" | "none";
