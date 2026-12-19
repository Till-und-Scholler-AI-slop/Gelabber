// Who can be mentioned in the message pane (issue #241), for its rows and
// its composer.
import { createContext, useContext } from "react";

import type { ChannelOption } from "../messages/channelLinks.ts";
import type { MentionMember, MentionRole } from "../messages/mentions.ts";

type Mentions = {
  members: readonly MentionMember[];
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
