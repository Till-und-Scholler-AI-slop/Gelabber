// Thin fetch wrapper for the Axum API: same-origin cookies, JSON in/out,
// `X-CSRF-Token` on every mutation, a hard timeout so no button ever spins
// forever, and the API's error envelope surfaced as `ApiError`.

import type { SessionStamp } from "../auth/scope.ts";
import type { User } from "../auth/types.ts";
import { randomUuid } from "../lib/uuid.ts";
import { reportServerVersion } from "../serverVersion.ts";
import { isUser, reportMalformed } from "./shapes.ts";

export type FieldCode =
  | "required"
  | "invalid"
  | "too_short"
  | "too_long"
  | "taken"
  /** The rules a member accepts, since the owner asked again (GEL-160). */
  | "outdated"
  | "wrong"
  /** A two-factor code that was used before (GEL-258). */
  | "used"
  | "stale"
  | "exclusive"
  | "unavailable"
  | "not_editable"
  | "too_large"
  | "mismatch"
  | "too_many"
  | "self"
  | "request_link"
  | "request_mention"
  | "request_text_only"
  | "limit"
  /** A friend code no account has (GEL-265). */
  | "unknown"
  /** The person picked to own a server is no member who can sign in. */
  | "not_member"
  /** A time that has to lie ahead, such as a measure's end (GEL-176). */
  | "past"
  /** A scheduled message's time under a minute or over 30 days ahead
   * (GEL-96); a reminder's gone by or over a year ahead (GEL-120). */
  | "too_soon"
  | "too_late"
  /** A name only the operators' conversation may carry: one ending in
   * "(Operator)" (GEL-191). */
  | "reserved"
  /** One of the most common passwords (GEL-251). */
  | "too_common"
  /** A new address that is the account's own already (GEL-273). */
  | "unchanged"
  /** A poll with fewer than two answers or more than ten (GEL-90). */
  | "count"
  /** A vote after the end of its poll (GEL-90). */
  | "ended"
  /** A poll, a line of the server's own, a message only its author reads, or
   * one of a direct message that is closed to the user (GEL-151). */
  | "not_forwardable"
  /** A role members choose themselves takes no permissions, and one with
   * permissions cannot be chosen (GEL-163). */
  | "self_assignable"
  | "permissions";

export type FieldErrors = Partial<Record<string, FieldCode>>;

export type ApiErrorCode =
  | "validation_failed"
  | "bad_request"
  | "unauthenticated"
  | "invalid_credentials"
  | "csrf_invalid"
  | "insecure_transport"
  | "forbidden"
  | "not_found"
  | "email_taken"
  | "email_unverified"
  | "token_invalid"
  | "theme_conflict"
  | "invite_invalid"
  /** A template link that is unknown, deleted or of a blocked server
   * (GEL-142). */
  | "template_invalid"
  | "banned"
  | "rate_limited"
  | "quota_exceeded"
  | "upstream_unavailable"
  | "upstream_quota"
  | "internal"
  /** Client-side: the answer is not what the server sends (GEL-420); the
   * request may still have done its work. */
  | "malformed_answer"
  | "network"
  | "timeout"
  | "invitation_required"
  | "invitation_invalid"
  | "account_disabled"
  /** A first factor that holds, for an account its owner deactivated: the
   * same sign-in again with `restore: true` restores it (GEL-287). */
  | "account_deactivated"
  /** The person asked for (a DM, a friend request, a server's new owner)
   * deactivated their account (GEL-287). */
  | "user_deactivated"
  /** The other person of a DM deleted their account (GEL-291): the
   * conversation stays readable and takes nothing new. */
  | "peer_deleted"
  | "server_blocked"
  | "oidc_unavailable"
  | "oidc_email_unverified"
  | "oidc_account_unverified"
  | "identity_taken"
  | "password_required"
  | "reauth_required"
  | "two_factor_on"
  /** A passkey no account here has, or a failed assertion (GEL-262). */
  | "passkey_rejected"
  /** Removing the account's last way to sign in (GEL-262). */
  | "last_sign_in_method"
  /** The account has the most passkeys it may have (GEL-262). */
  | "passkey_limit"
  | "oidc_wrong_origin"
  | "session_changed"
  | "join_request_required"
  | "join_request_declined"
  | "join_requests_full"
  | "already_member"
  | "owns_servers"
  | "export_pending"
  | "dm_not_allowed"
  | "message_request_pending"
  | "message_request_limit"
  | "already_friends"
  | "friend_request_declined"
  | "friend_requests_full"
  | "username_change_limit"
  | "blocked"
  | "dm_closed"
  | "blocks_full"
  /** The account keeps as many GIFs as it may (GEL-351). */
  | "gif_favourites_full"
  /** As many scheduled messages as an account may have (GEL-96). */
  | "scheduled_full"
  /** The conversation pins as many messages as it may (GEL-116). */
  | "pins_full"
  /** The server's whiteboard holds as many elements as it may (GEL-284). */
  | "whiteboard_full"
  /** A closed forum post takes no new replies (GEL-272). */
  | "post_closed"
  /** The forum has as many tags as it may (GEL-272). */
  | "forum_tags_full"
  /** As many saved messages as an account may have (GEL-120). */
  | "bookmarks_full"
  /** As many planned events as a server may have (GEL-280). */
  | "events_full"
  | "accounts_full"
  | "role_hierarchy"
  | "permission_not_held"
  /** The server has as many bots as it may (GEL-292). */
  | "bots_full"
  /** The channel or its server has as many webhooks as it may (GEL-337). */
  | "webhooks_full"
  | "own_manage_server"
  | "administrator_owner_only"
  /** More distinct mentions than the server allows; the body's `limit`
   * says how many (GEL-154). */
  | "too_many_mentions"
  /** The person's name contains a word the server blocks (GEL-154). */
  | "name_blocked"
  /** The caller has a timeout in the server; the body's `until` says
   * until when (GEL-113). */
  | "timed_out"
  /** The caller is a new member still waiting in the server; the body's
   * `until` says until when (GEL-157). */
  | "waiting_period"
  | "rules_not_accepted"
  /** The server pauses joins right now (GEL-157). */
  | "joins_paused"
  /** A pause in a shared server holds back new direct messages (GEL-157). */
  | "dms_paused"
  /** A group would have more than ten members (GEL-311). */
  | "group_full"
  /** Someone cannot be added to a group (GEL-311). The message names
   * them, in the reader's language, and never says why. */
  | "group_member_refused"
  /** The conversation cannot be called right now (GEL-322); why stays
   * unsaid. */
  | "call_unavailable"
  /** No call runs in the conversation any more (GEL-322). */
  | "call_over";

export class ApiError extends Error {
  readonly code: ApiErrorCode;
  readonly status: number;
  readonly fields: FieldErrors;
  readonly retryAfter: number | null;
  /** The whole error body, for codes that carry more than a message (such
   * as `owns_servers` with its `servers`). */
  readonly body: Readonly<Record<string, unknown>>;

  constructor(
    code: ApiErrorCode,
    status: number,
    message: string,
    fields: FieldErrors = {},
    retryAfter: number | null = null,
    body: Readonly<Record<string, unknown>> = {},
  ) {
    super(message);
    this.name = "ApiError";
    this.code = code;
    this.status = status;
    this.fields = fields;
    this.retryAfter = retryAfter;
    this.body = body;
  }

  /** The failed request's id (`request_id`), by which the server's log
   * finds it: on a server fault (5xx) only (GEL-216). */
  get reference(): string | null {
    const id = this.body.request_id;
    return this.status >= 500 && typeof id === "string" && id !== ""
      ? id
      : null;
  }
}

export const REQUEST_TIMEOUT_MS = 10_000;

// Same origin, fixed: attachment, GIF and image URLs name `/api` directly.
export const API_BASE = "/api";

let csrfToken: string | null = null;

export function setCsrfToken(token: string | null): void {
  csrfToken = token;
}

/**
 * Where the client reports what the server says about the session outside
 * of an explicit auth call: `null` on `401 unauthenticated` or when the
 * silent CSRF re-bootstrap comes back without a user. The session store
 * registers itself here (keeps this module free of a store import).
 */
export type SessionSinkOptions = {
  force?: boolean;
  shared?: boolean;
  /** Shared cookie state changed; its authoritative identity is still loading. */
  invalidate?: boolean;
  /** The session payload's `operator` flag, when the value came with one. */
  operator?: boolean;
};
export type SessionSink = (user: unknown, options?: SessionSinkOptions) => void;

let sessionSink: SessionSink | null = null;
let sessionScope: () => SessionStamp = () => ({
  userId: null,
  generation: 0,
  sharedGeneration: sessionCookieGeneration(),
});

// No profile, token, or cookie is persisted here. Storage is the synchronous
// fence; notifications merely prompt earlier cleanup of caches and media.
const COOKIE_STATE_KEY = "gelabber:auth-generation";
type CookieState = {
  generation: string;
  phase: "changing" | "settled" | "unknown";
  userId: string | null;
  /** A password change: the cookie changes, the signed-in account does not. */
  keepsAccount?: true;
  /** Signed out because the account was deleted or deactivated, for the
   * other tabs' notice. */
  ended?: AccountEnd;
};

/** How an account ended every one of its sessions itself: deleted for good
 * (#519), or deactivated until its next sign-in (GEL-287). */
export type AccountEnd = "deleted" | "deactivated";
let observedCookieState = "";
let adoptedCookieGeneration = "";
let reconcileSession: (() => Promise<void>) | null = null;
let reconciliation: Promise<void> | null = null;
let listening = false;

function readCookieState(): CookieState | null {
  if (typeof window === "undefined") return null;
  const raw = window.localStorage.getItem(COOKIE_STATE_KEY);
  if (raw === null) return null;
  const value: unknown = JSON.parse(raw);
  if (
    value === null ||
    typeof value !== "object" ||
    !("generation" in value) ||
    typeof value.generation !== "string" ||
    !("phase" in value) ||
    !["changing", "settled", "unknown"].includes(String(value.phase)) ||
    !("userId" in value) ||
    (value.userId !== null && typeof value.userId !== "string")
  ) {
    throw new DOMException(
      "Session coordination is unavailable.",
      "AbortError",
    );
  }
  return value as CookieState;
}

/** Whether the shared cookie state says the browser's account was deleted
 * (#519) or deactivated (GEL-287) and nobody has signed in since. */
export function sharedAccountEnd(): AccountEnd | null {
  try {
    const state = readCookieState();
    return state?.phase === "settled" && state.userId === null
      ? accountEndOf(state.ended)
      : null;
  } catch {
    return null;
  }
}

function accountEndOf(value: unknown): AccountEnd | null {
  return value === "deleted" || value === "deactivated" ? value : null;
}

export function sessionCookieGeneration(): string {
  return adoptedCookieGeneration;
}

/** Who and which cookie generation; the password-change mark is no change. */
function cookieFingerprint(state: CookieState | null): string {
  return state
    ? JSON.stringify([state.generation, state.phase, state.userId])
    : "";
}

function publishCookieState(state: CookieState): void {
  if (typeof window === "undefined") return;
  const serialized = JSON.stringify(state);
  // Fail closed when storage is unavailable: never change cookies without
  // first publishing the generation other tabs must check.
  window.localStorage.setItem(COOKIE_STATE_KEY, serialized);
  observedCookieState = cookieFingerprint(state);
  adoptedCookieGeneration = state.generation;
}

function scheduleReconciliation(): void {
  if (reconciliation || !reconcileSession) return;
  const request = Promise.resolve()
    .then(() => reconcileSession?.())
    .catch(() => {
      /* Remain anonymous on offline/failed reconciliation. */
    })
    .finally(() => {
      if (reconciliation === request) reconciliation = null;
    });
  reconciliation = request;
}

/** Always read current storage, never trust the (possibly delayed) event value. */
export function synchronizeSharedSession(): void {
  const state = readCookieState();
  if (!state && !observedCookieState) return;
  const fingerprint = cookieFingerprint(state);
  const userId = sessionScope().userId;
  // A password change: requests stamped before it turn stale, the account
  // and its caches stay. A sign-in, even as the same user, still releases.
  const sameAccount =
    userId !== null &&
    state?.keepsAccount === true &&
    state.phase !== "unknown" &&
    state.userId === userId;
  const mismatched = state?.phase !== "settled" || state?.userId !== userId;
  if (fingerprint !== observedCookieState) {
    observedCookieState = fingerprint;
    adoptedCookieGeneration = state?.generation ?? "";
    csrfToken = null;
    if (sameAccount) return;
    sessionSink?.(null, { force: true, shared: true, invalidate: true });
    scheduleReconciliation();
  } else if (mismatched && !sameAccount) {
    // An intent may have suppressed reconciliation when this generation was
    // first observed; the identity check also catches stamps taken too late.
    sessionSink?.(null, { shared: true, invalidate: true });
    scheduleReconciliation();
  }
}

/** Tests: forget the shared cookie state this module has seen. */
export function resetSharedSessionForTests(): void {
  observedCookieState = "";
  adoptedCookieGeneration = "";
  csrfToken = null;
}

export function setSessionReconciler(reconcile: () => Promise<void>): void {
  reconcileSession = reconcile;
  if (typeof window === "undefined" || listening) return;
  listening = true;
  window.addEventListener("storage", (event) => {
    if (event.key === COOKIE_STATE_KEY || event.key === null)
      synchronizeSharedSession();
  });
  window.addEventListener("pageshow", () => synchronizeSharedSession());
  window.addEventListener("focus", () => synchronizeSharedSession());
}

let cookieQueue: Promise<void> = Promise.resolve();
let warnedWithoutLocks = false;

/** Set-Cookie is applied by the browser before JS can discard a stale result.
 * Web Locks serialize cookie-changing auth requests across same-origin tabs.
 * Without a LockManager (insecure origins such as an API_ALLOW_PLAIN_HTTP LAN
 * test, non-browser callers) they are serialized within this tab only; the
 * cookie-state fence in localStorage still detects changes from other tabs. */
function withSessionCookieLock<T>(
  action: () => Promise<T>,
  signal?: AbortSignal,
): Promise<T> {
  if (typeof navigator !== "undefined" && navigator.locks) {
    return navigator.locks.request("gelabber:auth-cookies", { signal }, action);
  }
  if (typeof window !== "undefined" && !warnedWithoutLocks) {
    warnedWithoutLocks = true;
    console.warn(
      "[gelabber] auth: no Web Locks on this origin, sign-in and sign-out are serialized within this tab only.",
    );
  }
  // An abort while queued rejects like a lock request that never got the lock.
  const request = cookieQueue.then(() => {
    signal?.throwIfAborted();
    return action();
  });
  cookieQueue = request.then(
    () => undefined,
    () => undefined,
  );
  return request;
}

/** Tests: the lock itself, to see which actions it runs. */
export const withSessionCookieLockForTests = withSessionCookieLock;

function changesAuthCookies(
  path: string,
  { method, body }: RequestOptions,
): boolean {
  return (
    path === "/auth/session" ||
    (isSignInPath(path) && !isDesktopHandoff(body)) ||
    path === "/auth/password" ||
    isLogoutPath(path) ||
    accountEndOfRequest(path, method) !== null
  );
}

/** `DELETE /me` (#519) and `POST /me/deactivate` (GEL-287): every session
 * of the account ends, this browser's cookie with them, as on a logout. */
function accountEndOfRequest(path: string, method?: Method): AccountEnd | null {
  if (path === "/me" && method === "DELETE") return "deleted";
  if (path === "/me/deactivate" && method === "POST") return "deactivated";
  return null;
}

/** Auth requests whose refusal leaves the cookies as they were, so the tab
 * keeps its account instead of asking again who it is: a password change,
 * ending the account, "Add account" and a switch (GEL-281). */
function refusalChangesNothing(
  path: string,
  ending: AccountEnd | null,
): boolean {
  return (
    ending !== null ||
    path === "/auth/password" ||
    path === "/auth/accounts/add" ||
    path === "/auth/accounts/switch"
  );
}

/** A new device asks every 2 s whether it was approved (GEL-266), and gets
 * a session only once it was. */
const DEVICE_SIGN_IN_POLL = "/auth/device-sign-in/poll";

/**
 * Explicit sign-ins: credentials or a mailed link. Registration with
 * account mail answers `user: null` and leaves the browser signed out.
 */
function isSignInPath(path: string): boolean {
  return (
    path === "/auth/login" ||
    path === "/auth/login/mfa" ||
    path === "/auth/register" ||
    path === "/auth/verify-email" ||
    path === "/auth/password-reset/confirm" ||
    path === "/auth/oidc/complete" ||
    path === "/auth/accounts/switch" ||
    path === "/auth/passkey/login/finish" ||
    path === DEVICE_SIGN_IN_POLL
  );
}

/** A passkey sign-in for the desktop app (GEL-262): it answers where the
 * app takes over and sets no cookie in this browser. */
function isDesktopHandoff(body: unknown): boolean {
  return typeof body === "object" && body !== null && "desktop" in body;
}

/** Ends this browser's session: a sign-out, of one account or of all of
 * them, and "Add account", which leaves the account in use waiting. */
function isLogoutPath(path: string): boolean {
  return (
    path === "/auth/logout" ||
    path === "/auth/accounts/logout" ||
    path === "/auth/accounts/add"
  );
}

export function setSessionSink(sink: SessionSink | null): void {
  sessionSink = sink;
}

/** The store supplies identity/generation without a runtime store import. */
export function setSessionScope(source: () => SessionStamp): void {
  sessionScope = source;
}

function scopeHolds(stamp: SessionStamp): boolean {
  const current = sessionScope();
  return (
    current.userId === stamp.userId && current.generation === stamp.generation
  );
}

function requireScope(stamp: SessionStamp, signal?: AbortSignal): void {
  signal?.throwIfAborted();
  if (!scopeHolds(stamp)) throw staleSession();
}

function staleSession(): DOMException {
  return new DOMException("The session changed. Try again.", "AbortError");
}

function requireSharedScope(stamp: SessionStamp, signal?: AbortSignal): void {
  requireScope(stamp, signal);
  const shared = readCookieState();
  if (
    (shared?.generation ?? "") !== stamp.sharedGeneration ||
    (shared && (shared.phase !== "settled" || shared.userId !== stamp.userId))
  ) {
    synchronizeSharedSession();
    throw staleSession();
  }
}

export function getCsrfToken(): string | null {
  return csrfToken;
}

type Method = "GET" | "POST" | "PUT" | "PATCH" | "DELETE";

export type RequestOptions = {
  method?: Method;
  body?: unknown;
  signal?: AbortSignal;
  /** Carry the original intent through later steps (e.g. an upload). */
  scope?: SessionStamp;
  /** /auth/logout only: the identity captured before the optimistic logout. */
  logoutUserId?: string | null;
  /** Explicit credentials/logout are intents independent of cookie identity. */
  authIntent?: () => boolean;
  /** Replaces `REQUEST_TIMEOUT_MS` for this request (a large upload). */
  timeoutMs?: number;
};

type ErrorBody = {
  error?: string;
  message?: string;
  fields?: FieldErrors;
  retry_after?: number;
};

const KNOWN_CODES: ReadonlySet<string> = new Set<ApiErrorCode>([
  "validation_failed",
  "bad_request",
  "unauthenticated",
  "invalid_credentials",
  "csrf_invalid",
  "insecure_transport",
  "forbidden",
  "not_found",
  "email_taken",
  "email_unverified",
  "token_invalid",
  "theme_conflict",
  "invite_invalid",
  "template_invalid",
  "banned",
  "rate_limited",
  "quota_exceeded",
  "upstream_unavailable",
  "upstream_quota",
  "internal",
  "invitation_required",
  "invitation_invalid",
  "account_disabled",
  "account_deactivated",
  "user_deactivated",
  "peer_deleted",
  "server_blocked",
  "oidc_unavailable",
  "oidc_email_unverified",
  "oidc_account_unverified",
  "identity_taken",
  "password_required",
  "reauth_required",
  "two_factor_on",
  "passkey_rejected",
  "last_sign_in_method",
  "passkey_limit",
  "oidc_wrong_origin",
  "session_changed",
  "owns_servers",
  "export_pending",
  "join_request_required",
  "join_request_declined",
  "join_requests_full",
  "already_member",
  "dm_not_allowed",
  "message_request_pending",
  "message_request_limit",
  "already_friends",
  "friend_request_declined",
  "friend_requests_full",
  "username_change_limit",
  "blocked",
  "dm_closed",
  "blocks_full",
  "gif_favourites_full",
  "scheduled_full",
  "pins_full",
  "whiteboard_full",
  "post_closed",
  "forum_tags_full",
  "bookmarks_full",
  "events_full",
  "accounts_full",
  "role_hierarchy",
  "permission_not_held",
  "bots_full",
  "webhooks_full",
  "own_manage_server",
  "administrator_owner_only",
  "too_many_mentions",
  "name_blocked",
  "timed_out",
  "waiting_period",
  "rules_not_accepted",
  "joins_paused",
  "dms_paused",
  "group_full",
  "group_member_refused",
  "call_unavailable",
  "call_over",
]);

function toErrorCode(raw: string | undefined): ApiErrorCode {
  return raw !== undefined && KNOWN_CODES.has(raw)
    ? (raw as ApiErrorCode)
    : "internal";
}

/**
 * Performs one request. `path` is relative to `API_BASE` (e.g. `/auth/login`).
 * Responses with `csrf_token` in the body refresh the in-memory token, so a
 * caller never has to thread it through by hand.
 */
export async function api<T>(
  path: string,
  options: RequestOptions = {},
): Promise<T> {
  const stamp = options.scope ?? sessionScope();
  if (changesAuthCookies(path, options)) {
    return withSessionCookieLock(
      () => performAuthApi<T>(path, options, stamp),
      options.signal,
    );
  }
  return performApi<T>(path, options, stamp);
}

/** Reads a file, such as a picture that must stay in memory. */
export async function apiBlob(
  path: string,
  options: Pick<RequestOptions, "signal"> = {},
): Promise<Blob> {
  const stamp = sessionScope();
  requireSharedScope(stamp, options.signal);
  const response = await send(path, options);
  if (!response.ok) throwResponseError(response, await readJson(response));
  const blob = await response.blob();
  requireSharedScope(stamp, options.signal);
  return blob;
}

function requireAuthRequest(
  options: RequestOptions,
  stamp: SessionStamp,
): void {
  options.signal?.throwIfAborted();
  if (options.authIntent) {
    if (!options.authIntent()) throw staleSession();
  } else {
    requireScope(stamp, options.signal);
  }
}

/** The lock covers Set-Cookie, body decoding, the shared fence, and UI adoption. */
async function performAuthApi<T>(
  path: string,
  options: RequestOptions,
  stamp: SessionStamp,
): Promise<T> {
  requireAuthRequest(options, stamp);
  const explicit = path !== "/auth/session";
  // A device sign-in poll mostly answers "pending" and changes no cookie:
  // announcing each one would make every other tab check its session every
  // 2 s. It settles the new identity once it signs in, and marks it unknown
  // when its answer is lost.
  const quiet = path === DEVICE_SIGN_IN_POLL;
  const ending = accountEndOfRequest(path, options.method);
  const previous = readCookieState();
  let changing: CookieState | null = null;
  if (explicit && !quiet && typeof window !== "undefined") {
    changing = {
      generation: randomUuid(),
      phase: "changing",
      userId: previous?.userId ?? stamp.userId,
      // Until it is done, an ending may still be refused (wrong password).
      ...(path === "/auth/password" || ending
        ? { keepsAccount: true as const }
        : {}),
    };
    publishCookieState(changing);
  }
  try {
    const response = await requestWithCsrfRetry(path, options, stamp).catch(
      (error: unknown) => {
        if (quiet)
          publishCookieState({
            generation: randomUuid(),
            phase: "unknown",
            userId: null,
          });
        throw error;
      },
    );
    const payload = await readJson(response);
    // Even a superseded response has already changed the browser's cookies.
    // Publish its actual identity before allowing the next auth intent to send.
    const valid = response.ok && isSessionPayload(payload);
    const logout = response.ok && (isLogoutPath(path) || ending !== null);
    const user = logout ? null : valid ? payload.user : undefined;
    if (user !== undefined) {
      settleCookieIdentity(
        user?.id ?? null,
        changing?.generation,
        logout ? undefined : changing?.keepsAccount,
        ending ?? undefined,
      );
    } else if (
      changing &&
      refusalChangesNothing(path, ending) &&
      previous?.phase === "settled" &&
      // Without Web Locks another tab may have published since.
      readCookieState()?.generation === changing.generation &&
      response.status >= 400 &&
      response.status < 500 &&
      response.status !== 401
    ) {
      // Refused (wrong current password, validation, five accounts, an
      // account no longer waiting): nothing changed.
      publishCookieState({ ...previous, keepsAccount: true });
    } else if (changing) {
      // A failed/timed-out response might still have committed on the server.
      // A subsequent authoritative bootstrap is required, never guess the uid.
      publishCookieState({ ...changing, phase: "unknown", userId: null });
    }
    requireAuthRequest(options, stamp);
    if (!response.ok) throwResponseError(response, payload);
    // An account the client cannot read is a failed answer, not "nobody
    // signed in": sign-in shows its error, the bootstrap its retry (GEL-420).
    if (!logout && hasMalformedAccount(payload)) throw malformedAccount();
    rememberCsrf(payload);
    if (user !== undefined && !(logout && sessionScope().userId === null)) {
      sessionSink?.(user, {
        // A password change keeps the account, and with it its caches.
        force: explicit && !logout && path !== "/auth/password",
        operator: operatorFlag(payload),
      });
    }
    return payload as T;
  } finally {
    if (changing && readCookieState()?.phase === "changing") {
      publishCookieState({ ...changing, phase: "unknown", userId: null });
    }
  }
}

function settleCookieIdentity(
  userId: string | null,
  generation?: string,
  keepsAccount?: true,
  ended?: AccountEnd,
): void {
  if (typeof window === "undefined") return;
  const previous = readCookieState();
  const same =
    generation === undefined &&
    previous?.phase === "settled" &&
    previous.userId === userId;
  const end = ended ?? (same ? accountEndOf(previous.ended) : null);
  publishCookieState({
    generation: generation ?? (same ? previous.generation : randomUuid()),
    phase: "settled",
    userId,
    // Re-settling the same session keeps its mark for tabs that see it late.
    ...(keepsAccount || (same && previous.keepsAccount)
      ? { keepsAccount: true as const }
      : {}),
    // So does an ending's sign-out, re-settled by another tab's 401.
    ...(end ? { ended: end } : {}),
  });
}

function throwResponseError(response: Response, payload: unknown): never {
  const body = (payload ?? {}) as ErrorBody;
  throw new ApiError(
    toErrorCode(body.error),
    response.status,
    body.message ?? `Request failed with status ${response.status}`,
    body.fields ?? {},
    typeof body.retry_after === "number" ? body.retry_after : null,
    body,
  );
}

async function performApi<T>(
  path: string,
  options: RequestOptions,
  stamp: SessionStamp,
): Promise<T> {
  // Synchronous pre-fetch fence catches identity changes before notifications
  // have arrived. Ordinary reads do not hold the auth lock while on the wire.
  requireSharedScope(stamp, options.signal);
  const response = await requestWithCsrfRetry(path, options, stamp);
  const payload = await readJson(response);
  // Recheck under the auth lock: no account switch can occur between checking
  // the shared generation and handing this payload to the caller/cache.
  return withSessionCookieLock(async () => {
    requireSharedScope(stamp, options.signal);
    if (!response.ok) {
      if (
        toErrorCode((payload as ErrorBody | null)?.error) === "unauthenticated"
      ) {
        settleCookieIdentity(null);
        sessionSink?.(null);
      }
      throwResponseError(response, payload);
    }
    rememberCsrf(payload);
    return payload as T;
  }, options.signal);
}

// A stale token (server restarted, cookie expired, other tab logged out)
// yields exactly one silent re-bootstrap and retry; a second failure is
// surfaced to the caller.
async function requestWithCsrfRetry(
  path: string,
  options: RequestOptions,
  stamp: SessionStamp,
): Promise<Response> {
  const first = await send(path, options);
  if (first.status !== 403 || (options.method ?? "GET") === "GET") {
    return first;
  }
  const body = (await peekJson(first)) as ErrorBody | null;
  if (body?.error !== "csrf_invalid") {
    return first;
  }
  const refresh = () => retryWithSession(path, options, stamp, first);
  // Auth already holds this lock. Other mutations keep bootstrap+retry in
  // one critical section so another tab cannot switch cookies between them.
  return changesAuthCookies(path, options)
    ? refresh()
    : withSessionCookieLock(refresh, options.signal);
}

async function retryWithSession(
  path: string,
  options: RequestOptions,
  stamp: SessionStamp,
  first: Response,
): Promise<Response> {
  const auth = changesAuthCookies(path, options);
  const requireIntent = () =>
    auth
      ? requireAuthRequest(options, stamp)
      : requireSharedScope(stamp, options.signal);
  requireIntent();
  const session = await send("/auth/session", { signal: options.signal });
  const payload = await readJson(session);
  requireIntent();
  // A failed or malformed bootstrap cannot authorize another write.
  if (!session.ok || !isSessionPayload(payload)) return first;

  const isLogout = isLogoutPath(path);
  const isSignIn = isSignInPath(path);
  const expectedId =
    isLogout && options.logoutUserId !== undefined
      ? options.logoutUserId
      : stamp.userId;
  const actualId = payload.user?.id ?? null;
  if (!isLogout && !isSignIn) {
    // Synchronize this tab even when another tab changed the cookie. That
    // new identity must never inherit the old mutation's intent.
    rememberCsrf(payload);
    settleCookieIdentity(actualId);
    sessionSink?.(payload.user, { operator: operatorFlag(payload) });
  }
  // Credentials express an explicit sign-in intent, independent of whichever
  // account owns the shared cookie. An anonymous logout also revokes a sign-in
  // response that was still in flight when the user chose to log out.
  if (
    !isSignIn &&
    !(isLogout && expectedId === null) &&
    actualId !== expectedId
  ) {
    throw new DOMException("The session changed. Try again.", "AbortError");
  }
  // Logout deliberately keeps the UI anonymous while retrying for the
  // original account, and never adopts the bootstrap user.
  requireIntent();
  if (isLogout || isSignIn) rememberCsrf(payload);
  return send(path, options);
}

function isSessionPayload(payload: unknown): payload is {
  user: User | null;
  csrf_token: string;
} {
  if (
    payload === null ||
    typeof payload !== "object" ||
    !("user" in payload) ||
    !("csrf_token" in payload) ||
    typeof payload.csrf_token !== "string" ||
    !payload.csrf_token
  )
    return false;
  return payload.user === null || isUser(payload.user);
}

/** A session answer whose account is there but not whole. */
function hasMalformedAccount(payload: unknown): boolean {
  if (
    payload === null ||
    typeof payload !== "object" ||
    !("user" in payload) ||
    payload.user === null ||
    isUser(payload.user)
  )
    return false;
  reportMalformed("session user", payload.user);
  return true;
}

function malformedAccount(): ApiError {
  return new ApiError("internal", 0, "The server sent a malformed account.");
}

/** `operator` of a session payload: anything but `true` is no operator. */
function operatorFlag(payload: unknown): boolean {
  return (
    payload !== null &&
    typeof payload === "object" &&
    "operator" in payload &&
    payload.operator === true
  );
}

// Local clock minus server clock, from the latest API response's `Date`.
let clockOffsetMs = 0;

/** Server wall clock (second precision), independent of a skewed local clock. */
export function serverNow(): number {
  return Date.now() - clockOffsetMs;
}

function rememberServerClock(response: Response): void {
  const date = Date.parse(response.headers.get("Date") ?? "");
  if (Number.isFinite(date)) clockOffsetMs = Date.now() - date;
}

async function send(path: string, options: RequestOptions): Promise<Response> {
  const method = options.method ?? "GET";
  const headers = new Headers({
    Accept: "application/json",
    // Without it a v0.32 server leaves forums out (GEL-272).
    // remove in v0.34
    "X-Gelabber-Knows": "forums",
  });
  // A Blob (avatar upload) goes out as is, typed by the browser.
  const raw = options.body instanceof Blob ? options.body : null;
  if (raw) {
    headers.set("Content-Type", raw.type || "application/octet-stream");
  } else if (options.body !== undefined) {
    headers.set("Content-Type", "application/json");
  }
  if (method !== "GET" && csrfToken) {
    headers.set("X-CSRF-Token", csrfToken);
  }

  const signal = timeoutSignal(
    options.timeoutMs ?? REQUEST_TIMEOUT_MS,
    options.signal,
  );

  try {
    const response = await fetch(`${API_BASE}${path}`, {
      method,
      headers,
      credentials: "same-origin",
      body:
        raw ??
        (options.body === undefined ? undefined : JSON.stringify(options.body)),
      signal,
    });
    rememberServerClock(response);
    return response;
  } catch (error) {
    if (error instanceof DOMException && error.name === "TimeoutError") {
      throw new ApiError("timeout", 0, "Request timed out.");
    }
    if (error instanceof DOMException && error.name === "AbortError") {
      throw error;
    }
    throw new ApiError("network", 0, "Network error.");
  }
}

/**
 * Aborts with `signal` or after `ms`, whichever comes first. By hand where
 * `AbortSignal.any` is missing (Safari < 17.4, Firefox < 124, Chrome < 116).
 */
export function timeoutSignal(ms: number, signal?: AbortSignal): AbortSignal {
  const timeout = AbortSignal.timeout(ms);
  if (!signal) return timeout;
  if (typeof AbortSignal.any === "function")
    return AbortSignal.any([signal, timeout]);
  const controller = new AbortController();
  const sources = [signal, timeout];
  const abort = (source: AbortSignal) => {
    for (const other of sources) other.removeEventListener("abort", onAbort);
    controller.abort(source.reason);
  };
  function onAbort(this: AbortSignal) {
    abort(this);
  }
  const fired = sources.find((source) => source.aborted);
  if (fired) abort(fired);
  else for (const source of sources) source.addEventListener("abort", onAbort);
  return controller.signal;
}

function rememberCsrf(payload: unknown): void {
  if (
    payload !== null &&
    typeof payload === "object" &&
    "csrf_token" in payload &&
    typeof payload.csrf_token === "string"
  ) {
    csrfToken = payload.csrf_token;
    // Session answers name the server's version (GEL-283).
    if ("server_version" in payload)
      reportServerVersion(payload.server_version);
  }
}

async function readJson(response: Response): Promise<unknown> {
  const text = await response.text();
  if (text.length === 0) {
    return null;
  }
  try {
    return JSON.parse(text) as unknown;
  } catch {
    return null;
  }
}

async function peekJson(response: Response): Promise<unknown> {
  return readJson(response.clone());
}
