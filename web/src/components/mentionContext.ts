// Who can be mentioned in the message pane (issue #241), for its rows and
// its composer.
import { createContext, useContext, useMemo } from "react";

import type { ChannelOption } from "../messages/channelLinks.ts";
import {
  namedIn,
  type MentionMember,
  type MentionMembers,
  type MentionRole,
  type Named,
} from "../messages/mentions.ts";

type Mentions = {
  members: MentionMembers;
  /** Who the `@…` suggestions offer: `members`, or in a channel limited
   * to roles only those who can read it. */
  mentionable: readonly MentionMember[];
  /** The server's roles (GEL-107); none in a DM. */
  roles: readonly MentionRole[];
  /** The server's channels a `#name` links (GEL-338); none in a DM. */
  channels: readonly ChannelOption[];
  me: string | undefined;
  /** `@everyone` / `@here` are offered (server channels), and with them
   * every role. */
  keywords: boolean;
  /** Asks who the names in a draft can mean while `members` is `partial`;
   * `members.named` has the answer. */
  lookUp?: (text: string) => void;
};

export const MentionContext = createContext<Mentions>({
  members: [],
  mentionable: [],
  roles: [],
  channels: [],
  me: undefined,
  keywords: false,
});

export function useMentions(): Mentions {
  return useContext(MentionContext);
}

/** The names in a draft that are sent as mentions and channel links;
 * `picked` as `toWire` takes it. */
export function useNamed(
  draft: string,
  picked: ReadonlyMap<string, string>,
): Named[] {
  const { members, roles, channels } = useMentions();
  return useMemo(
    () => namedIn(draft, members, roles, picked, channels),
    [draft, members, roles, picked, channels],
  );
}
