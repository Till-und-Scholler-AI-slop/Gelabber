// Who is signed in, as far as this tab knows. The store is the single
// source of truth for the UI; the API calls below update it *before* the
// router moves, so login/logout feel instant and never trigger a reload.

import { create } from "zustand";

import {
  api,
  ApiError,
  setCsrfToken,
  setSessionScope,
  setSessionSink,
  setSessionReconciler,
  sharedAccountEnd,
  synchronizeSharedSession,
  type AccountEnd,
  type SessionSinkOptions,
} from "../api/client.ts";
import { isUser, malformed, whole } from "../api/wire.ts";
import { translate } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { currentLocale } from "../i18n/locale.ts";
import { syncPush } from "../pwa/push.ts";
import type { ConsentBody } from "./consent.ts";
import {
  forgetAccountHere,
  noteAccountInUse,
  rememberAccountHere,
} from "./accountsHere.ts";
import { releaseUserScope } from "./release.ts";
import {
  invalidateSessionRequests,
  stampHolds,
  takeSessionStamp,
  takeStamp,
} from "./scope.ts";
import { useSession } from "./store.ts";
import { asksForCode } from "./codeStep.ts";
import type { DesktopHandoff } from "./desktopHandoff.ts";
import type { DeviceSignInPoll } from "./deviceSignIn.ts";
import {
  createPasskey,
  getPasskey,
  type CreationOptionsJSON,
  type RegistrationJSON,
  type RequestOptionsJSON,
} from "./passkeys.ts";
import type {
  AuthenticatorSetup,
  CodeRequired,
  LogoutResponse,
  OidcCompleteResponse,
  OidcPending,
  OidcStartBody,
  ProfilePatch,
  SessionResponse,
  SignInMethods,
  SignInResult,
  StepUp,
  User,
} from "./types.ts";

export { useSession, type SessionState, type SessionStatus } from "./store.ts";

/** Request failures are not proof that the server ended the session. */
export const useSessionProblems = create<{
  bootstrap: string | null;
  logout: string | null;
  /** A session check is running; a failed one stays reported meanwhile. */
  checking: boolean;
  /** When the next automatic check starts (epoch ms), while one is due. */
  retryAt: number | null;
}>(() => ({ bootstrap: null, logout: null, checking: false, retryAt: null }));

/** Waits between automatic session checks that a server answered with an
 * error, or that nobody looks at. */
const SESSION_RETRY_MS = [2_000, 5_000, 15_000, 30_000] as const;
/** While no server answers someone who looks at the page: as often as an
 * open app looks for its gateway, as a restart takes seconds; calmer after
 * the first minute. */
const AWAY_RETRY_MS = 2_000;
const AWAY_RETRIES = 30;
const AWAY_LONG_RETRY_MS = 5_000;

/** Up to this wait the next check is a moment away: the notice says that it
 * is trying, not each start and end of a check. */
export const TRYING_MS = 3_000;

/** Failed checks in a row, apart by whether a server answered. */
let silentChecks = 0;
let refusedChecks = 0;

/** No answer, or a proxy's that the server behind it gave none. */
function serverAway(error: unknown): boolean {
  if (!(error instanceof ApiError) || error.retryAfter !== null) return false;
  return (
    error.code === "network" ||
    error.code === "timeout" ||
    (error.status >= 502 && error.status <= 504)
  );
}

function nextSessionCheck(error: unknown): number {
  const away = serverAway(error);
  const failures = away ? (silentChecks += 1) : (refusedChecks += 1);
  const hidden =
    typeof document !== "undefined" && document.visibilityState === "hidden";
  const step =
    away && !hidden
      ? failures <= AWAY_RETRIES
        ? AWAY_RETRY_MS
        : AWAY_LONG_RETRY_MS
      : SESSION_RETRY_MS[Math.min(failures, SESSION_RETRY_MS.length) - 1]!;
  // Spread out, so that waiting apps do not all ask at the same moment, and
  // never before the server allows it.
  const asked = error instanceof ApiError ? (error.retryAfter ?? 0) * 1000 : 0;
  return Math.max(
    step * (0.8 + Math.random() * 0.4),
    asked + Math.min(asked, AWAY_LONG_RETRY_MS) * Math.random() * 0.2,
  );
}

let retryTimer: ReturnType<typeof setTimeout> | undefined;
let watchingConnection = false;

function onConnectionHint(event: Event): void {
  if (
    event.type === "visibilitychange" &&
    document.visibilityState !== "visible"
  )
    return;
  void retrySession();
}

function watchConnection(watch: boolean): void {
  if (watch === watchingConnection) return;
  watchingConnection = watch;
  const method = watch ? "addEventListener" : "removeEventListener";
  // `globalThis` is the window in a browser and has no events elsewhere.
  if (typeof globalThis.addEventListener === "function")
    globalThis[method]("online", onConnectionHint);
  if (typeof document !== "undefined")
    document[method]("visibilitychange", onConnectionHint);
}

/** Ends the automatic retries: the session is known again. */
function stopSessionRetry(): void {
  clearTimeout(retryTimer);
  retryTimer = undefined;
  silentChecks = 0;
  refusedChecks = 0;
  watchConnection(false);
  useSessionProblems.setState({ retryAt: null });
}

/**
 * After a failed check, tries again by itself: on a timer, and at once when
 * the browser is back online or the app is looked at again.
 */
function scheduleSessionRetry(error: unknown): void {
  const delay = nextSessionCheck(error);
  clearTimeout(retryTimer);
  retryTimer = setTimeout(() => void retrySession(), delay);
  watchConnection(true);
  useSessionProblems.setState({ retryAt: Date.now() + delay });
}

/** Checks the session now, instead of waiting for the next retry. */
export function retrySession(): Promise<void> {
  clearTimeout(retryTimer);
  retryTimer = undefined;
  useSessionProblems.setState({ retryAt: null });
  return ensureSession();
}

let failedLogoutUserId: string | null = null;
let loggedOutHere = false;

/**
 * Whether this tab's own logout ended the last session, as opposed to an
 * expired cookie or a logout elsewhere.
 */
export function loggedOutOnPurpose(): boolean {
  return loggedOutHere;
}

/** Why the server ended a session, as the gateway's close frame says
 * (GEL-83, `docs/native/protocol-gateway.md` §1.5). */
export type SessionEndReason =
  "expired" | "signed_out" | "password_changed" | "disabled" | AccountEnd;

export function isSessionEndReason(value: unknown): value is SessionEndReason {
  return (
    value === "expired" ||
    value === "signed_out" ||
    value === "password_changed" ||
    value === "disabled" ||
    value === "deleted" ||
    value === "deactivated"
  );
}

let endReason: SessionEndReason | null = null;

/**
 * The gateway said the session ended, and why. Kept until the session
 * check that follows: a sign-in elsewhere in this browser that replaced
 * the cookie lets the socket reconnect instead ([`forgetSessionEnd`]).
 */
export function noteSessionEnd(reason: SessionEndReason): void {
  endReason = reason;
}

/** A socket opened again: whatever it said before no longer holds. */
export function forgetSessionEnd(): void {
  endReason = null;
}

/** Why the last session ended, `null` when no close frame said so. */
export function sessionEndReason(): SessionEndReason | null {
  return endReason;
}

let endedHere: AccountEnd | null = null;

/** How this tab's own deletion (#519) or deactivation (GEL-287) of the
 * account ended the session, if it did. */
export function accountEndedHere(): AccountEnd | null {
  return endedHere;
}

/** How another tab of this browser ended the account, if it did. */
export function accountEndedElsewhere(): AccountEnd | null {
  return sharedAccountEnd();
}

/**
 * `operator` comes with session payloads; without it (a profile write that
 * answered with a user) the same account keeps the flag it had.
 */
function applySession(
  user: User | null,
  force = false,
  operator?: boolean,
): void {
  const previous = useSession.getState();
  const previousId = previous.user?.id ?? null;
  const nextId = user?.id ?? null;
  if (user) {
    loggedOutHere = false;
    endedHere = null;
    endReason = null;
  }
  stopSessionRetry();
  useSessionProblems.setState({ bootstrap: null });
  if (user && failedLogoutUserId !== null && user.id !== failedLogoutUserId) {
    failedLogoutUserId = null;
    useSessionProblems.setState({ logout: null });
  }
  useSession.setState({
    status: user ? "authenticated" : "anonymous",
    user,
    operator:
      user !== null &&
      (operator ?? (previousId === nextId && previous.operator)),
  });
  // Same account (profile rename, CSRF refresh) keeps its cache. A different
  // id, or nobody, drops the previous account before the next paint.
  if (force || previousId !== nextId) {
    releaseUserScope(nextId);
  }
}

// Anything the API client learns about the session on the side (a 401, a
// re-bootstrap) lands here, so a session that died in another tab flips
// this tab to anonymous as instantly as an explicit logout would.
function receiveSession(value: unknown, options?: SessionSinkOptions): void {
  if (options?.invalidate) {
    const previous = useSession.getState();
    // A newly loaded document already awaits its bootstrap. Initial pageshow
    // must not turn "not yet known" into a confirmed anonymous session or
    // invalidate the request the route guard is waiting for.
    if (previous.status === "unknown") return;
    if (activeAuthIntent === null || previous.user !== null) {
      useSession.setState({ status: "unknown", user: null, operator: false });
    }
    if (options.force || previous.user !== null) releaseUserScope(null);
    return;
  }
  const user = isUser(value) ? value : null;
  // Foreign cookies must not replace an explicitly requested login/register.
  if (options?.shared && user && activeAuthIntent !== null) return;
  applySession(user, options?.force, options?.operator);
}
setSessionSink(receiveSession);
setSessionScope(takeSessionStamp);

let bootstrap: Promise<void> | null = null;
let authIntent = 0;
let activeAuthIntent: number | null = null;
setSessionReconciler(async () => {
  if (activeAuthIntent !== null) return;
  await ensureSession();
});

/**
 * Resolves once the server has told us who we are (and handed out the CSRF
 * token). Concurrent callers share one request; after a failure the next
 * caller retries.
 */
export function ensureSession(): Promise<void> {
  // Guards must await a pending reconciliation even if a callback has just
  // adopted its result and the shared bootstrap has not finished yet.
  if (bootstrap) return bootstrap;
  if (useSession.getState().status !== "unknown") {
    return Promise.resolve();
  }
  const stamp = takeSessionStamp();
  // A reported failure stays until an attempt succeeds, so the notice does
  // not vanish and come back with every retry.
  useSessionProblems.setState({ checking: true });
  const canFallback = () => {
    const current = takeSessionStamp();
    // Initial pageshow may adopt shared metadata while this bootstrap loads.
    // Local intent/identity changes still supersede its anonymous fallback.
    return (
      bootstrap === request &&
      current.userId === stamp.userId &&
      current.generation === stamp.generation
    );
  };
  const request = api<SessionResponse>("/auth/session")
    .then(() => {
      if (useSession.getState().status === "unknown" && canFallback())
        applySession(null);
    })
    .catch((error: unknown) => {
      if (canFallback()) {
        // Keep the identity unresolved: no authenticated content and no false
        // logout redirect while the API or network is unavailable.
        useSessionProblems.setState({
          bootstrap: translate(auth, "session.checkFailed"),
        });
        scheduleSessionRetry(error);
      }
    })
    .finally(() => {
      if (bootstrap === request) bootstrap = null;
      // A sign-in may have dropped this request; a newer check still runs.
      if (bootstrap === null) useSessionProblems.setState({ checking: false });
    });
  bootstrap = request;
  return bootstrap;
}

/**
 * Asks the server whether this tab's session still holds, for a signed-in
 * tab with no request of its own that would notice (a refused socket). A
 * session that ended signs the tab out; a failure leaves it as it is.
 */
export async function checkSession(): Promise<void> {
  if (useSession.getState().status !== "authenticated") return;
  if (activeAuthIntent !== null || bootstrap) return;
  try {
    await api<SessionResponse>("/auth/session");
  } catch {
    // Offline or superseded: the socket keeps retrying.
  }
}

function startAuthIntent(): number {
  invalidateSessionRequests();
  bootstrap = null;
  activeAuthIntent = ++authIntent;
  return authIntent;
}

function finishAuthIntent(intent: number): void {
  if (activeAuthIntent !== intent) return;
  activeAuthIntent = null;
  synchronizeSharedSession();
}

async function signIn(path: string, body: object): Promise<SignInResult> {
  const answer = await signInSession<SignInAnswer>(path, body);
  return asksForCode(answer) ? answer : answer.user;
}

type SignInAnswer = (SessionResponse & { user: User }) | CodeRequired;

/** `signIn` with the whole answer, for routes that say more than the user. */
async function signInSession<T extends SessionResponse | CodeRequired>(
  path: string,
  body: object,
): Promise<T> {
  const intent = startAuthIntent();
  useSessionProblems.setState({ bootstrap: null });
  try {
    const session = await api<T>(path, {
      method: "POST",
      body,
      authIntent: () => authIntent === intent,
    });
    if (authIntent !== intent)
      throw new DOMException("The session changed. Try again.", "AbortError");
    if (!asksForCode(session)) {
      failedLogoutUserId = null;
      useSessionProblems.setState({ logout: null });
    }
    return session;
  } finally {
    finishAuthIntent(intent);
  }
}

/**
 * Asks a sign-in to restore the account if its owner deactivated it
 * (GEL-287); without it such an account is refused with
 * `account_deactivated` and stays as it is.
 */
export type Restore = { restore?: boolean };

/** The body field for `Restore`: sent only when asked for. */
function restoreField({ restore }: Restore): { restore?: true } {
  return restore ? { restore: true } : {};
}

/**
 * Signs in with a password. An unconfirmed account is refused with
 * `email_unverified` and, unless `resendConfirmation` is false, mailed a new
 * confirmation link.
 */
export async function login(
  email: string,
  password: string,
  {
    resendConfirmation = true,
    ...restore
  }: { resendConfirmation?: boolean } & Restore = {},
): Promise<SignInResult> {
  return signIn("/auth/login", {
    email,
    password,
    resend_confirmation: resendConfirmation,
    ...restoreField(restore),
  });
}

/**
 * The code step of an account with two-factor sign-in (GEL-258): a code of
 * the authenticator app, or a recovery code, for the `ticket` the sign-in
 * answered. A ticket that is used or expired is refused with
 * `token_invalid`.
 */
export async function signInWithCode(
  ticket: string,
  code: string,
): Promise<User> {
  const session = await signInSession<SessionResponse & { user: User }>(
    "/auth/login/mfa",
    { ticket, code },
  );
  return session.user;
}

/** A passkey ceremony the server started; `ceremony` finishes it once. */
type Ceremony<Options> = { ceremony: string; options: Options };

/** The prompt for a passkey sign-in: any passkey of this site, or with the
 * two-factor `ticket` one of that account's (GEL-262). */
async function promptPasskey(ticket: string | undefined) {
  const started = await api<Ceremony<RequestOptionsJSON>>(
    "/auth/passkey/login/start",
    { method: "POST", body: ticket ? { ticket } : {} },
  );
  const credential = await getPasskey(started.options);
  return { ceremony: started.ceremony, credential };
}

/**
 * Signs in with a passkey (GEL-262), with nothing typed. With the `ticket`
 * of the code step it stands in for the code. Either way the passkey counts
 * as both factors. A closed prompt throws `PasskeyPromptError`. An account
 * its owner deactivated is refused as `account_deactivated` unless
 * `restore` (GEL-287).
 */
export async function signInWithPasskey(
  ticket?: string,
  { restore = false }: { restore?: boolean } = {},
): Promise<User> {
  const signed = await promptPasskey(ticket);
  const session = await signInSession<SessionResponse & { user: User }>(
    "/auth/passkey/login/finish",
    {
      ...signed,
      ...(ticket ? { ticket } : {}),
      ...(restore ? { restore } : {}),
    },
  );
  return session.user;
}

/**
 * Asks whether a signed-in device approved this one (GEL-266). Once it did,
 * this tab is signed in, as after a password; `"expired"` when the code no
 * longer works, so the caller shows a new one.
 */
export async function pollDeviceSignIn(
  secret: string,
): Promise<DeviceSignInPoll> {
  let answer:
    | { result: "pending" }
    | (SessionResponse & { result: "signed_in"; user: User });
  try {
    answer = await api("/auth/device-sign-in/poll", {
      method: "POST",
      body: { secret },
    });
  } catch (error) {
    if (error instanceof ApiError && error.code === "token_invalid")
      return "expired";
    throw error;
  }
  if (answer.result !== "signed_in") return "pending";
  failedLogoutUserId = null;
  useSessionProblems.setState({ logout: null });
  return answer.user;
}

/**
 * A passkey sign-in for the desktop app (GEL-262): this browser stays as it
 * is, and the answer is the app's own address to go on to.
 */
export async function signInForDesktop(
  desktop: DesktopHandoff,
): Promise<string> {
  const signed = await promptPasskey(undefined);
  const answer = await api<{ redirect: string }>("/auth/passkey/login/finish", {
    method: "POST",
    body: { ...signed, desktop },
  });
  return answer.redirect;
}

/**
 * Signs the new account in, or resolves to `null` when the server mails a
 * confirmation link first (account mail on); the tab stays signed out then.
 */
export async function register(
  email: string,
  password: string,
  name: string,
  username: string,
  codes: AdmissionCodes,
  consent: ConsentBody,
): Promise<User | null> {
  // The new account keeps the language this device shows.
  const session = await signInSession<SessionResponse>("/auth/register", {
    email,
    password,
    name,
    username,
    locale: currentLocale(),
    ...codes,
    ...consent,
  });
  return session.user;
}

/** What admits a new account on an invitation-only instance: a beta
 * invitation's code, or the code of the server invite being followed. */
export type AdmissionCodes = { invitation?: string; server_invite?: string };

/**
 * Opens a mailed confirmation link with the account's password; this tab
 * is signed in afterwards.
 */
export async function verifyEmail(
  token: string,
  password: string,
  restore: Restore = {},
): Promise<SignInResult> {
  return signIn("/auth/verify-email", {
    token,
    password,
    ...restoreField(restore),
  });
}

/**
 * Sets a new password through a mailed reset link. Every session of the
 * account ends; this tab is signed in with a fresh one, or `signedIn` asks
 * for a code first. `providersRemoved`
 * counts the provider sign-ins the reset dropped because they did not
 * belong to the confirmed address.
 */
export async function resetPassword(
  token: string,
  password: string,
  restore: Restore = {},
): Promise<{ signedIn: SignInResult; providersRemoved: number }> {
  const answer = await signInSession<
    SignInAnswer & { providers_removed: number }
  >("/auth/password-reset/confirm", {
    token,
    password,
    ...restoreField(restore),
  });
  return {
    signedIn: asksForCode(answer) ? answer : answer.user,
    providersRemoved: answer.providers_removed,
  };
}

/**
 * Asks for a new confirmation link for an account whose address was never
 * confirmed. The answer is the same for every address, and nobody signs in.
 */
export async function requestConfirmationMail(email: string): Promise<void> {
  await api<Record<string, never>>("/auth/verify-email/resend", {
    method: "POST",
    body: { email },
  });
}

/** Asks for a reset link. The answer is the same for unknown addresses. */
export async function requestPasswordReset(email: string): Promise<void> {
  await api<Record<string, never>>("/auth/password-reset", {
    method: "POST",
    body: { email },
  });
}

/** Optimistically release the current account, then revoke its cookie.
 * The other accounts signed in here stay (GEL-281). */
export function logout(): Promise<void> {
  return endSession("/auth/logout");
}

/** "Sign out of all accounts" (GEL-281): every account signed in on this
 * browser, as `logout` does it for the one in use. */
export function logoutAll(): Promise<void> {
  forgetAccountHere(null);
  return endSession("/auth/accounts/logout");
}

async function endSession(path: string): Promise<void> {
  const logoutUserId = useSession.getState().user?.id ?? failedLogoutUserId;
  const intent = startAuthIntent();
  useSessionProblems.setState({ logout: null });
  loggedOutHere = true;
  if (logoutUserId) forgetAccountHere(logoutUserId);
  applySession(null);
  try {
    await api<LogoutResponse>(path, {
      method: "POST",
      logoutUserId,
      authIntent: () => authIntent === intent,
    });
    if (authIntent === intent) failedLogoutUserId = null;
  } catch {
    if (authIntent === intent) {
      failedLogoutUserId = logoutUserId;
      useSessionProblems.setState({
        logout: translate(auth, "session.logoutUnconfirmed"),
      });
    }
  } finally {
    finishAuthIntent(intent);
  }
}

/** How the person confirms ending the account: the password, or the
 * account's address when it has none, and a `code` while two-factor
 * sign-in is on. */
export type AccountConfirmation = ({ password: string } | { email: string }) & {
  code?: string;
};

/** The account in use is about to wait on this browser: it keeps its
 * drafts and unsent messages here (accountsHere.ts). */
function waitsHere(): void {
  const id = useSession.getState().user?.id;
  if (!id) return;
  rememberAccountHere(id);
  noteAccountInUse(null);
}

/** After a switch or "Add account", refused or not: whoever the tab has now
 * is the account in use. */
function noteWhoIsInUse(): void {
  noteAccountInUse(useSession.getState().user?.id ?? null);
}

/**
 * "Add account" (GEL-281): the account in use waits on this browser, signed
 * in, and the tab is signed out for the next sign-in, which then ends no
 * session. Refused with `accounts_full` while five accounts are signed in
 * here; the tab stays as it was then.
 */
export async function addAccount(): Promise<void> {
  waitsHere();
  const intent = startAuthIntent();
  useSessionProblems.setState({ logout: null });
  try {
    await api<LogoutResponse>("/auth/accounts/add", {
      method: "POST",
      authIntent: () => authIntent === intent,
    });
    loggedOutHere = true;
  } finally {
    noteWhoIsInUse();
    finishAuthIntent(intent);
  }
}

/**
 * Switches to `userId`, an account waiting on this browser (GEL-281): the
 * tab drops what it held of the account in use and loads the other one,
 * as after a sign-in. Refused with `not_found` when that account is no
 * longer signed in here.
 */
export async function switchAccount(userId: string): Promise<User> {
  waitsHere();
  try {
    const session = await signInSession<SessionResponse & { user: User }>(
      "/auth/accounts/switch",
      { user_id: userId },
    );
    return session.user;
  } finally {
    noteWhoIsInUse();
  }
}

/**
 * How the account ends: deactivated until its next sign-in (GEL-287), or
 * deleted (#519), its messages staying for others without the name or
 * deleted with it (GEL-291).
 */
export type AccountEnding =
  { end: "deactivated" } | { end: "deleted"; keepMessages: boolean };

/**
 * Deletes the account (`DELETE /api/me`, #519; after the operator's grace
 * period, GEL-291), or deactivates it until its next sign-in
 * (`POST /api/me/deactivate`, GEL-287). Every session ends, this tab's too,
 * as on a logout; a refusal (wrong password, servers still owned) leaves it
 * signed in.
 */
export async function endAccount(
  ending: AccountEnding,
  confirmation: AccountConfirmation,
): Promise<void> {
  const before = { loggedOutHere, endedHere };
  // Set before the answer flips the store, so the guards see why.
  loggedOutHere = true;
  endedHere = ending.end;
  try {
    await api<LogoutResponse>(
      ending.end === "deleted" ? "/me" : "/me/deactivate",
      ending.end === "deleted"
        ? {
            method: "DELETE",
            body: { ...confirmation, keep_messages: ending.keepMessages },
          }
        : { method: "POST", body: confirmation },
    );
  } catch (error) {
    ({ loggedOutHere, endedHere } = before);
    throw error;
  }
}

/**
 * Sets a new password. The server ends every session of the account and
 * answers with a fresh one for this browser; the account and its caches stay.
 * `code` is asked for while two-factor sign-in is on.
 */
export async function changePassword(
  currentPassword: string,
  password: string,
  code?: string,
): Promise<User> {
  const session = await api<SessionResponse & { user: User }>(
    "/auth/password",
    {
      method: "POST",
      body: { current_password: currentPassword, password, code },
    },
  );
  // Ending the old sessions dropped this browser's push subscription too.
  void syncPush().catch(() => {
    // Push is extra; the next start subscribes again.
  });
  return session.user;
}

/**
 * Sets the first password of an account that signs in only through a
 * provider. Like `changePassword`, every other session ends. The API wants
 * a recent sign-in for this (`reauth_required`).
 */
export async function setPassword(
  password: string,
  code?: string,
): Promise<User> {
  const session = await api<SessionResponse & { user: User }>(
    "/auth/password",
    {
      method: "POST",
      body: { password, code },
    },
  );
  void syncPush().catch(() => {
    // Push is extra; the next start subscribes again.
  });
  return session.user;
}

/**
 * What `POST /api/auth/email` did (GEL-273): with account mail a link went
 * to the new address, which counts only once it is opened; without, the
 * address changed at once.
 */
export type EmailChange = { kind: "sent" } | { kind: "changed"; user: User };

/**
 * Asks to move the account to `email`, confirmed with the current password
 * (none for an account without one; the API then wants a recent sign-in)
 * and a `code` while two-factor sign-in is on. Sessions stay; a change
 * made at once replaces the account in the store.
 */
export async function changeEmail(
  email: string,
  currentPassword: string | undefined,
  code?: string,
): Promise<EmailChange> {
  const stamp = takeStamp();
  const answer = await api<{ user?: unknown }>("/auth/email", {
    method: "POST",
    body: { email, current_password: currentPassword, code },
  });
  if (answer.user === undefined) return { kind: "sent" };
  const user = whole(answer.user, isUser, "account");
  if (stampHolds(stamp) && user.id === stamp.userId) {
    useSession.setState({ status: "authenticated", user });
  }
  return { kind: "changed", user };
}

/**
 * Opens the link `changeEmail` mailed to the new address; resolves to that
 * address. Works signed in or not; a signed-in tab asks for its account
 * again, which may be the one that changed.
 */
export async function confirmEmailChange(token: string): Promise<string> {
  const answer = await api<{ email?: unknown }>("/auth/email/confirm", {
    method: "POST",
    body: { token },
  });
  if (typeof answer.email !== "string") throw malformed("address", answer);
  void checkSession();
  return answer.email;
}

/** How long `startOidc` stays busy after leaving, should the page stay. */
export const OIDC_LEAVING_MS = 20_000;

/**
 * Leaves for the provider's sign-in page. The page is left by a plain
 * navigation: the shell's CSP allows no form post to another origin.
 *
 * The promise stays open while the page unloads, so the button that started
 * it stays busy: a second click would start a second flow whose binding
 * cookie replaces this one's. It settles when the browser brings the page
 * back from its history, or after `OIDC_LEAVING_MS` if the page never left.
 */
export async function startOidc(
  provider: string,
  options: {
    purpose: OidcStartBody["purpose"];
    redirect?: string | undefined;
    currentPassword?: string | undefined;
    invitation?: string | undefined;
  } & Restore,
): Promise<void> {
  const body: OidcStartBody = {
    purpose: options.purpose,
    ...restoreField(options),
  };
  if (options.redirect) body.redirect = options.redirect;
  if (options.currentPassword !== undefined)
    body.current_password = options.currentPassword;
  if (options.invitation) body.invitation = options.invitation;
  const { url } = await api<{ url: string }>(
    `/auth/oidc/${encodeURIComponent(provider)}/start`,
    { method: "POST", body },
  );
  window.location.assign(url);
  await new Promise<void>((resolve) => {
    const done = () => {
      clearTimeout(timer);
      window.removeEventListener("pageshow", back);
      resolve();
    };
    const back = (event: PageTransitionEvent) => {
      if (event.persisted) done();
    };
    const timer = setTimeout(done, OIDC_LEAVING_MS);
    window.addEventListener("pageshow", back);
  });
}

/** The first sign-in a name-step token stands for; does not use it up. */
export function oidcPending(
  token: string,
  signal?: AbortSignal,
): Promise<OidcPending> {
  return api<OidcPending>("/auth/oidc/pending", {
    method: "POST",
    body: { token },
    ...(signal ? { signal } : {}),
  });
}

/**
 * Creates the account of a first provider sign-in with its chosen name;
 * this tab is signed in afterwards, as after `login`.
 */
export function completeOidc(
  token: string,
  name: string,
  username: string,
  consent: ConsentBody,
): Promise<OidcCompleteResponse> {
  // The new account keeps the language this device shows.
  return signInSession<OidcCompleteResponse>("/auth/oidc/complete", {
    token,
    name,
    username,
    locale: currentLocale(),
    ...consent,
  });
}

/** How the signed-in account can sign in: password and providers. */
export function signInMethods(signal?: AbortSignal): Promise<SignInMethods> {
  return api<SignInMethods>("/auth/methods", signal ? { signal } : {});
}

/** Detaches a provider; the API refuses while the account has no password. */
export function disconnectProvider(provider: string): Promise<SignInMethods> {
  return api<SignInMethods>(`/auth/oidc/${encodeURIComponent(provider)}`, {
    method: "DELETE",
  });
}

/**
 * Starts setting up two-factor sign-in (GEL-258). Nothing is on until
 * `confirmAuthenticator`, and a second call starts over. An account without
 * a password needs a recent sign-in instead (`reauth_required`).
 */
export function setUpAuthenticator(
  currentPassword?: string,
): Promise<AuthenticatorSetup> {
  return api<AuthenticatorSetup>("/auth/totp/setup", {
    method: "POST",
    body: { current_password: currentPassword },
  });
}

/** Turns two-factor sign-in on with a code of the app, and answers the
 * recovery codes. The server shows them only this once. */
export async function confirmAuthenticator(code: string): Promise<string[]> {
  const answer = await api<{ recovery_codes: string[] }>("/auth/totp/confirm", {
    method: "POST",
    body: { code },
  });
  return answer.recovery_codes;
}

/** Replaces the recovery codes; the old ones stop working. */
export async function newRecoveryCodes(code: string): Promise<string[]> {
  const answer = await api<{ recovery_codes: string[] }>(
    "/auth/recovery-codes",
    { method: "POST", body: { code } },
  );
  return answer.recovery_codes;
}

/** The first half of adding a passkey (GEL-262): the confirmation, then
 * the browser's prompt. A closed prompt throws `PasskeyPromptError`. */
export async function createAccountPasskey(
  stepUp: StepUp,
): Promise<{ ceremony: string; credential: RegistrationJSON }> {
  const started = await api<Ceremony<CreationOptionsJSON>>(
    "/auth/passkeys/register/start",
    { method: "POST", body: stepUp },
  );
  const credential = await createPasskey(started.options);
  return { ceremony: started.ceremony, credential };
}

/** The second half: the server keeps the passkey under `name`. A refused
 * name leaves the ceremony open, so it can be sent again. */
export function saveAccountPasskey(
  created: { ceremony: string; credential: RegistrationJSON },
  name: string,
): Promise<SignInMethods> {
  return api<SignInMethods>("/auth/passkeys/register/finish", {
    method: "POST",
    body: { ...created, name },
  });
}

/** Removes a passkey; the API refuses the account's last way to sign in. */
export function removePasskey(
  id: string,
  stepUp: StepUp,
): Promise<SignInMethods> {
  return api<SignInMethods>(`/auth/passkeys/${encodeURIComponent(id)}`, {
    method: "DELETE",
    body: stepUp,
  });
}

/** Turns two-factor sign-in off; the recovery codes go with it. */
export function turnOffAuthenticator(code: string): Promise<SignInMethods> {
  return api<SignInMethods>("/auth/totp", { method: "DELETE", body: { code } });
}

/**
 * Profile writes in flight, for every profile form of this tab. The count
 * lives here, not in the form: a write keeps running after its form
 * unmounts, and a form mounted again meanwhile must not start a second one,
 * whose late or failed answer would put an older user back into the store.
 */
export const useProfileWrites = create<{ pending: number }>(() => ({
  pending: 0,
}));

/**
 * Claims the single profile write slot synchronously, before the write
 * starts. Returns its (idempotent) release, or `null` while another
 * profile write is in flight.
 */
export function claimProfileWrite(): (() => void) | null {
  if (useProfileWrites.getState().pending > 0) return null;
  useProfileWrites.setState((state) => ({ pending: state.pending + 1 }));
  let released = false;
  return () => {
    if (released) return;
    released = true;
    useProfileWrites.setState((state) => ({
      pending: Math.max(0, state.pending - 1),
    }));
  };
}

/**
 * Optimistic: the new name/avatar show up at once; on error the previous
 * user is restored and the error goes back to the form. A username waits for
 * the server: it may belong to someone else.
 *
 * The user id and generation are captured before the request. Success and
 * rollback both no-op once that stamp is stale, so a slow PATCH from the
 * previous account cannot overwrite whoever is signed in now. A response
 * that actually changes the user id still goes through `applySession`.
 */
export async function updateProfile(patch: ProfilePatch): Promise<User> {
  const previous = useSession.getState().user;
  const stamp = takeStamp();
  if (previous && stamp) {
    const optional: Partial<User> = {};
    for (const [field, value] of Object.entries(patch)) {
      if (
        field !== "name" &&
        field !== "username" &&
        typeof value === "string"
      ) {
        Object.assign(optional, { [field]: value.trim() || null });
      }
    }
    useSession.setState({
      user: {
        ...previous,
        ...optional,
        ...(patch.name !== undefined ? { name: patch.name.trim() } : {}),
      },
    });
  }
  try {
    const user = await api<unknown>("/me", {
      method: "PATCH",
      body: patch,
    }).then((value) => whole(value, isUser, "account"));
    if (stampHolds(stamp)) {
      if (user.id === stamp.userId) {
        useSession.setState({ status: "authenticated", user });
      } else {
        applySession(user);
      }
    }
    return user;
  } catch (error) {
    // Roll back the optimistic write only while this attempt's account is
    // still the one in the store. A 401 or a later login must win.
    if (previous && stampHolds(stamp)) {
      useSession.setState({ user: previous });
    }
    throw error;
  }
}

/**
 * Reads the account again after a reconnect: a change made on another
 * device meanwhile sent this tab nothing (GEL-111). Dropped when the
 * account changed here in the meantime; a failure leaves it as it is.
 */
export async function rereadAccount(): Promise<void> {
  const before = useSession.getState().user;
  const stamp = takeStamp();
  if (!before) return;
  try {
    const user = whole(await api<unknown>("/me"), isUser, "account");
    if (stampHolds(stamp) && useSession.getState().user === before)
      useSession.setState({ user });
  } catch {
    // Offline again: the next connection reads it.
  }
}

/**
 * Uploads an image rendered by `renderCrop` at `AVATAR_TARGET`; the profile then points at
 * it (#208). Not optimistic: the new URL only exists once the server
 * stored the file.
 */
export async function uploadAvatar(image: Blob): Promise<User> {
  return uploadProfileImage("/me/avatar", image);
}

/** Uploads a banner rendered at `BANNER_TARGET`; same rules as the avatar. */
export async function uploadBanner(image: Blob): Promise<User> {
  return uploadProfileImage("/me/banner", image);
}

/**
 * Makes an earlier uploaded picture (`GET /api/me/avatars`) the current one
 * again (GEL-332); the replaced upload takes its place in that list.
 */
export async function chooseRecentAvatar(file: string): Promise<User> {
  return uploadProfileImage(`/me/avatar/${encodeURIComponent(file)}`);
}

async function uploadProfileImage(path: string, image?: Blob): Promise<User> {
  const stamp = takeStamp();
  const user = await api<unknown>(path, { method: "PUT", body: image }).then(
    (value) => whole(value, isUser, "account"),
  );
  if (stampHolds(stamp)) {
    if (user.id === stamp.userId) {
      useSession.setState({ status: "authenticated", user });
    } else {
      applySession(user);
    }
  }
  return user;
}

/** Test/dev helper: forget everything this tab knows. */
export function resetSessionForTests(): void {
  bootstrap = null;
  authIntent += 1;
  activeAuthIntent = null;
  failedLogoutUserId = null;
  loggedOutHere = false;
  endedHere = null;
  endReason = null;
  stopSessionRetry();
  useSessionProblems.setState({
    bootstrap: null,
    logout: null,
    checking: false,
    retryAt: null,
  });
  setCsrfToken(null);
  setSessionSink(receiveSession);
  setSessionScope(takeSessionStamp);
  useSession.setState({ status: "unknown", user: null, operator: false });
  releaseUserScope(null);
}
