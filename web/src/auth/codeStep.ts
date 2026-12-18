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
  return `/sign-in/code${search}#ticket=${signedIn.ticket}`;
}
