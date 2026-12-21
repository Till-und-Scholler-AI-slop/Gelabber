// A friend code (#563) as the API stores it, `K7QX-M2PD`, and the link that
// shares it (GEL-285): `{origin}/friend/K7QX-M2PD` opens "Hinzufügen" with
// the code in the field, after signing in if needed. The desktop app reads
// the same link.

/** `backend/api/src/friends/code.rs`: no look-alikes `0`/`O`, `1`/`I`. */
const ALPHABET = /^[ABCDEFGHJKLMNPQRSTUVWXYZ23456789]{8}$/;

/** A code in its stored shape: two groups of four, joined by a dash. */
export type FriendCode = string & { readonly __brand: "FriendCode" };

/** What was typed or linked, in any case, with or without spaces and the
 * dash, as the API reads it; null for anything that cannot be a code. */
export function parseFriendCode(raw: string): FriendCode | null {
  const bare = raw.toUpperCase().replace(/[\s-]/g, "");
  return ALPHABET.test(bare)
    ? (`${bare.slice(0, 4)}-${bare.slice(4)}` as FriendCode)
    : null;
}

/** The path of a friend link; the desktop app matches it too. */
export function friendLinkPath(code: string): string {
  return `/friend/${code}`;
}

/** The link that shares `code` from this instance. */
export function friendLink(origin: string, code: string): string {
  return `${origin}${friendLinkPath(code)}`;
}
