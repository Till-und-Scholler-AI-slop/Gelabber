// The question before an `@everyone` or `@here` in a large server (GEL-340).
// The desktop app asks the same (desktop/ui/src/screens/chat/mass_mention.rs).

import type { PresenceMap } from "../ws/live.ts";
import { splitMentions } from "./mentions.ts";

/** A server with more members than this asks. */
export const ASKS_ABOVE = 25;

/** How many other people a mention reaches; not `exact` where it is at most
 * that many. */
export type Reach = { count: number; exact: boolean };

const crowds = (text: string) => {
  const kinds = splitMentions(text, []).map((part) => part.kind);
  return { everyone: kinds.includes("everyone"), here: kinds.includes("here") };
};

/** The same where all that is known is that a large server has `others`
 * members beside the author. */
export function massMentionUpTo(text: string, others: number): Reach | null {
  const { everyone, here } = crowds(text);
  return everyone || here ? { count: others, exact: false } : null;
}

/** Whom sending `text` would notify all at once; null where nobody asks:
 * without `@everyone` or `@here`, in a small server and where it reaches
 * nobody. `online` is who is there, undefined while that is not known. */
export function massMentionReach(
  text: string,
  {
    memberCount,
    audience,
    me,
    online,
  }: {
    memberCount: number;
    /** Who can see the channel. */
    audience: readonly { id: string; bot?: boolean }[];
    me: string | undefined;
    online: PresenceMap | undefined;
  },
): Reach | null {
  if (memberCount <= ASKS_ABOVE) return null;
  const { everyone, here } = crowds(text);
  if (!everyone && !here) return null;
  const others = audience.filter(({ id, bot }) => id !== me && !bot);
  const reached =
    everyone || !online ? others : others.filter(({ id }) => online[id]);
  return reached.length > 0
    ? { count: reached.length, exact: everyone || online !== undefined }
    : null;
}
