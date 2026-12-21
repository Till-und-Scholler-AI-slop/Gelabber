// The name a person shows by (GEL-313): the viewer's nickname for them,
// else their account's name. Only for what the viewer reads: a mention, a
// quote, a report and the initials of a picture keep the account's name.

import { personName } from "../components/personName.ts";

/** Someone as a name shows them: the account's name, and whether the
 * account is deleted (GEL-291). */
export type NamedPerson = { id: string; name: string; deleted?: boolean };

/** The name to show for someone: the viewer's nickname for them, else
 * their name, "Gelöschtes Konto" for a deleted account. */
export function displayName(
  person: NamedPerson,
  nicknames: ReadonlyMap<string, string>,
): string {
  if (person.deleted) return personName(person);
  return nicknames.get(person.id) ?? person.name;
}
