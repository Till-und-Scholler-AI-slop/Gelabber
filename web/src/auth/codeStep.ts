// The code step of an account with two-factor sign-in (GEL-258): the first
// step answers a ticket instead of a session, and `/sign-in/code` sends it
// with a code. The ticket travels in the fragment, which reaches no log, as
// the server's own redirect after a provider sign-in does.

import type { CodeRequired, SignInResult } from "./types.ts";

/** Whether a sign-in wants a code before it starts the session. */
export function asksForCode<T extends object>(
  answer: T,
): answer is Extract<T, CodeRequired> {
  return "mfa_required" in answer && answer.mfa_required === true;
}

/** Where a sign-in leads: to `redirect`, through the code step if asked. */
export function afterSignIn(
  signedIn: SignInResult | CodeRequired,
  redirect: string | undefined,
): string {
  if (!asksForCode(signedIn)) return redirect ?? "/";
  const search = redirect ? `?${new URLSearchParams({ redirect })}` : "";
  const passkey = signedIn.passkey === true ? "&passkey=1" : "";
  return `/sign-in/code${search}#ticket=${signedIn.ticket}${passkey}`;
}

/** Whether the code step may offer the account's passkey instead (GEL-262):
 * `passkey=1` next to the ticket in the fragment. */
export function offersPasskey(hash: string): boolean {
  return new URLSearchParams(hash.replace(/^#/, "")).get("passkey") === "1";
}
