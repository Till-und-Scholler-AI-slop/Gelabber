import {
  massMentionReach,
  massMentionUpTo,
  type Reach,
} from "../messages/massMention.ts";
import { usePresenceStore } from "../ws/live.ts";
import { useMentions } from "./mentionContext.ts";

/** Whom a text notifies all at once, where the user is asked first
 * (`MassMentionBar`): in a message or a new post of the server `serverId`.
 * Who will be online when it goes out `later` is not known. */
export function useMassMentionReach(serverId: string | undefined) {
  const { members, mentionable, me, keywords } = useMentions();
  return (text: string, later = false): Reach | null => {
    if (!keywords || serverId === undefined) return null;
    // Of a very large server whose list is on its way only the size is known.
    if (members.partial && members.named?.memberCount)
      return massMentionUpTo(text, members.named.memberCount - 1);
    return massMentionReach(text, {
      memberCount: members.length,
      audience: mentionable,
      me,
      online: later
        ? undefined
        : usePresenceStore.getState().byServer[serverId],
    });
  };
}
