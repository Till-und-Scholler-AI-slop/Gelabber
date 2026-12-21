// The name a person shows by. Outside a server (GEL-313): the viewer's
// nickname for them, else their account's name. Inside a server (GEL-91)
// the nickname they set there comes between the two. Only for what the
// viewer reads: a mention, a quote, a report and the initials of a picture
// keep the account's name.

import { personName } from "../components/personName.ts";
import type { Member } from "../servers/types.ts";

/** Someone as a name shows them: the account's name, and whether the
 * account is deleted (GEL-291). */
export type NamedPerson = { id: string; name: string; deleted?: boolean };

/** The nicknames members set themselves in one server, by user id. `null`
 * outside a server, where none applies. */
export type ServerNicknames = ReadonlyMap<string, string> | null;

/** A person as the viewer sees them. */
export type ShownPerson = {
  id: string;
  /** What the viewer reads. */
  name: string;
  /** The account's name, "Gelöschtes Konto" for a deleted account: the
   * initials of a picture, and what goes out to others. */
  accountName: string;
  /** Their picture; a server's own picture (GEL-94) belongs here. */
  avatarUrl: string | null;
};

/** The nicknames of a server's members, by user id. */
export function serverNicknames(
  members: readonly Pick<Member, "user_id" | "nickname">[],
): ReadonlyMap<string, string> {
  return new Map(
    members.flatMap((member) =>
      member.nickname ? [[member.user_id, member.nickname] as const] : [],
    ),
  );
}

/** The name to show for someone: the viewer's nickname for them, else
 * their nickname in the server, else their name; "Gelöschtes Konto" for a
 * deleted account. */
export function displayName(
  person: NamedPerson,
  nicknames: ReadonlyMap<string, string>,
  server: ServerNicknames = null,
): string {
  if (person.deleted) return personName(person);
  return nicknames.get(person.id) ?? server?.get(person.id) ?? person.name;
}

/** `person` as the viewer sees them; `server` as `displayName` takes it. */
export function shownPerson(
  person: NamedPerson & { avatar_url?: string | null },
  nicknames: ReadonlyMap<string, string>,
  server: ServerNicknames,
): ShownPerson {
  return {
    id: person.id,
    name: displayName(person, nicknames, server),
    accountName: personName(person),
    avatarUrl: person.avatar_url ?? null,
  };
}
