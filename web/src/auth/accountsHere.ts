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
/** The account in use, or the last one whose session ended. `HERE_KEY` lists
 * it too, so only this tells it from the waiting ones. */
const IN_USE_KEY = "gelabber:account-in-use";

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

/** `id` came into use here; `null`: the one in use goes waiting. */
export function noteAccountInUse(id: string | null): void {
  try {
    if (id === null) globalThis.localStorage?.removeItem(IN_USE_KEY);
    else globalThis.localStorage?.setItem(IN_USE_KEY, id);
  } catch {
    /* Without storage no account waits here (`accountsHere`). */
  }
}

/** The accounts signed in here besides the one last in use, whose session
 * may have ended (saved/sync.ts). */
export function waitingAccounts(): string[] {
  let inUse: string | null = null;
  try {
    inUse = globalThis.localStorage?.getItem(IN_USE_KEY) ?? null;
  } catch {
    /* As above. */
  }
  return accountsHere().filter((id) => id !== inUse);
}
