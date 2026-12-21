// Server tags (GEL-98): the short badge of a listed server that a member
// may wear after their name. It is part of how a name is drawn
// (`nameStyle`), and shows in messages, the member list and profile cards.

import { record, text } from "../api/shapes.ts";

export type ServerTag = {
  /** Two servers may have the same tag; the listing tells them apart. */
  server_id: string;
  text: string;
  /** One standard emoji in front of the text. */
  emoji: string | null;
};

/** The tag an answer or a frame carries, or `null` for none and for a shape
 * this client cannot show. A v0.28 server sends none (remove in v0.30). */
export function serverTag(value: unknown): ServerTag | null {
  if (!record(value) || !text(value.server_id) || !text(value.text))
    return null;
  return {
    server_id: value.server_id,
    text: value.text,
    emoji: text(value.emoji) ? value.emoji : null,
  };
}
