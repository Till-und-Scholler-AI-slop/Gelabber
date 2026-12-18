// A deleted account (GEL-291) stays in messages, shared files and DMs as its
// id, without a name or picture; every surface calls it the same.

import { translate } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";

export type Person = { name: string; deleted?: boolean };

/** The name to show: "Gelöschtes Konto" for a deleted account. */
export function personName(person: Person): string {
  return person.deleted ? translate(common, "deletedPerson") : person.name;
}
