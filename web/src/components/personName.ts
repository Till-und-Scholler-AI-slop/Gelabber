// A deleted account (GEL-291) stays in messages, shared files and DMs as its
// id, without a name or picture; every surface calls it the same.

import { translate } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { members } from "../i18n/catalogs/members.ts";

export type Person = { name: string; deleted?: boolean };

/** The name to show: "Gelöschtes Konto" for a deleted account. */
export function personName(person: Person): string {
  return person.deleted ? translate(common, "deletedPerson") : person.name;
}

/** `shown`, the name a popup or a notification shows for `author`, with the
 * label of a bot (GEL-292) or a webhook (GEL-337), which has no other room
 * there. In front: a long name is cut at its end. */
export function notifiedName(
  author: { bot?: boolean; webhook?: boolean },
  shown: string,
): string {
  if (author.webhook) return `${translate(members, "webhook.label")} ${shown}`;
  return author.bot ? `${translate(members, "bot.label")} ${shown}` : shown;
}
