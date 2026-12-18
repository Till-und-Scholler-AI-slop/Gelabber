// Which accounts wait signed in on this browser (GEL-281), as far as this
// tab knows: what the server last listed, and an account that went waiting
// here since. A leaf, so drafts.ts and outbox.ts can read it. An account
// whose session ended elsewhere stays until the next list.

/**
 * Accounts still signed in here, besides the one in use: their drafts and
 * unsent messages stay in this browser when another account comes into use
 * (drafts.ts, outbox.ts). Only ids, no profile and no token.
 */
const HERE_KEY = "gelabber:accounts-here";

export function accountsHere(): string[] {
  try {
    const value: unknown = JSON.parse(
      globalThis.localStorage?.getItem(HERE_KEY) ?? "[]",
    );
    return Array.isArray(value)
      ? value.filter((id): id is string => typeof id === "string")
      : [];
  } catch {
    return [];
  }
}

/** Exactly `ids` are signed in here, as the server listed them. */
export function keepAccountsHere(ids: string[]): void {
  try {
    if (ids.length > 0)
      globalThis.localStorage?.setItem(HERE_KEY, JSON.stringify(ids));
    else globalThis.localStorage?.removeItem(HERE_KEY);
  } catch {
    /* Without storage only the account in use keeps its drafts. */
  }
}

/** `id` is signed in here. */
export function rememberAccountHere(id: string): void {
  const ids = accountsHere();
  if (!ids.includes(id)) keepAccountsHere([...ids, id]);
}

/** `id` signs out here; `null`: every account does. */
export function forgetAccountHere(id: string | null): void {
  keepAccountsHere(id === null ? [] : accountsHere().filter((x) => x !== id));
}
