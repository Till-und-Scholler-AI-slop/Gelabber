// What the person menu asks of the app (GEL-313), drawn by hosts mounted
// once: the menu closes as an entry is chosen, and the row it opened on can
// scroll away, while the nickname or a moderator's question is answered.

import { create } from "zustand";

import type { FriendPerson } from "../friends/types.ts";
import type { Member, ServerDetail } from "../servers/types.ts";

/** Whose nickname is being set: `NicknameHost` asks for it. */
export type NicknameTarget = {
  id: string;
  name: string;
  /** The nickname they have now, which the field starts with. */
  nickname: string;
};

export const useNicknameTarget = create<{ target: NicknameTarget | null }>(
  () => ({ target: null }),
);

export const askNickname = (target: NicknameTarget) =>
  useNicknameTarget.setState({ target });

export const closeNickname = () => useNicknameTarget.setState({ target: null });

/** Whose profile `ProfileHost` shows: a friend picked in another profile,
 * which closes as it is left (GEL-102). */
export const useProfileTarget = create<{ target: FriendPerson | null }>(() => ({
  target: null,
}));

export const openProfile = (target: FriendPerson) =>
  useProfileTarget.setState({ target });

export const closeProfile = () => useProfileTarget.setState({ target: null });

/** Whose listing card `ListingCardHost` shows: the server of a clicked
 * server tag (GEL-98). */
export const useListingCardTarget = create<{ serverId: string | null }>(() => ({
  serverId: null,
}));

export const openListingCard = (serverId: string) =>
  useListingCardTarget.setState({ serverId });

export const closeListingCard = () =>
  useListingCardTarget.setState({ serverId: null });

/** A moderator's action on a member that asks first: `ModerationHost`
 * asks the member profile's questions. */
export type ModerationRequest = {
  server: Pick<
    ServerDetail,
    "id" | "name" | "role" | "permissions" | "owner_id" | "members" | "roles"
  >;
  member: Member;
  action: "timeout" | "kick" | "ban" | "transfer";
};

export const useModerationRequest = create<{
  request: ModerationRequest | null;
}>(() => ({ request: null }));

export const askModeration = (request: ModerationRequest) =>
  useModerationRequest.setState({ request });

export const closeModeration = () =>
  useModerationRequest.setState({ request: null });

/** "Erwähnen": `@name ` for the composer of a channel, which takes it. */
export type MentionRequest = {
  channelId: string;
  person: { id: string; name: string };
  /** Tells two requests for the same person apart. */
  n: number;
};

export const useMentionRequest = create<{ request: MentionRequest | null }>(
  () => ({ request: null }),
);

export const requestMention = (
  channelId: string,
  person: { id: string; name: string },
) =>
  useMentionRequest.setState((state) => ({
    request: { channelId, person, n: (state.request?.n ?? 0) + 1 },
  }));

export const takeMention = () => useMentionRequest.setState({ request: null });
