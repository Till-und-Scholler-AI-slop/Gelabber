// How a person shows. Outside a server (GEL-313): by the viewer's nickname
// for them, else their account's name, with their account's picture. Inside
// a server the nickname they set there (GEL-91) comes between the two, and
// their picture there (GEL-94) replaces the account's. Only for what the
// viewer reads: a mention, a quote, a report and the initials of a picture
// keep the account's name.

import { personName } from "../components/personName.ts";
import type { Member, ServerLook } from "../servers/types.ts";

/** Someone as a name shows them: the account's name, and whether the
 * account is deleted (GEL-291). */
export type NamedPerson = { id: string; name: string; deleted?: boolean };

/** What the members of one server show there, by user id. `null` outside a
 * server, where none applies. */
export type ServerLooks = ReadonlyMap<string, ServerLook> | null;

/** A person as the viewer sees them. */
export type ShownPerson = {
  id: string;
  /** What the viewer reads. */
  name: string;
  /** The account's name, "Gelöschtes Konto" for a deleted account: the
   * initials of a picture, and what goes out to others. */
  accountName: string;
  /** Their picture in the server, else their account's. */
  avatarUrl: string | null;
};

/** What a server's members show there; who shows only the account's is
 * left out. */
export function serverLooks(
  members: readonly (Pick<Member, "user_id"> & ServerLook)[],
): NonNullable<ServerLooks> {
  return new Map(
    members
      .filter((member) => member.nickname || member.server_avatar_url)
      .map((member) => [member.user_id, member]),
  );
}

/** A member's picture in their server. */
export function memberPicture(
  member: Pick<Member, "avatar_url" | "server_avatar_url">,
): string | null {
  return member.server_avatar_url ?? member.avatar_url;
}

/** The name to show for someone: the viewer's nickname for them, else
 * their nickname in the server, else their name; "Gelöschtes Konto" for a
 * deleted account. */
export function displayName(
  person: NamedPerson,
  nicknames: ReadonlyMap<string, string>,
  server: ServerLooks = null,
): string {
  if (person.deleted) return personName(person);
  return (
    nicknames.get(person.id) ?? server?.get(person.id)?.nickname ?? person.name
  );
}

/** `person` as the viewer sees them; `server` as `displayName` takes it. */
export function shownPerson(
  person: NamedPerson & { avatar_url?: string | null },
  nicknames: ReadonlyMap<string, string>,
  server: ServerLooks,
): ShownPerson {
  return {
    id: person.id,
    name: displayName(person, nicknames, server),
    accountName: personName(person),
    avatarUrl:
      server?.get(person.id)?.server_avatar_url ?? person.avatar_url ?? null,
  };
}
