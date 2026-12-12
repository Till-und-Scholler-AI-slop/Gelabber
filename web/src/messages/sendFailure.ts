// Why a send failed, in words the failed row can show (#581), and whether
// sending the same again can help (GEL-216). Where the server named a reason
// it is told; otherwise the stage's generic text, with the status and code
// for a refusal so it is not a dead end, or a server fault's reference.

import { ApiError, type ApiErrorCode } from "../api/client.ts";
import { errorMessage, fieldMessages, shownReference } from "../auth/rules.ts";
import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { formatTime } from "../i18n/format.ts";
import type { SendStage } from "./pending.ts";

const generic = {
  presign: "send.presignFailed",
  upload: "send.uploadFailed",
  bind: "send.bindFailed",
} as const;

/** The row's text, and whether "Erneut senden" is offered: not where the
 * same request would fail again until something else changes. */
export type SendFailure = { text: string; retry: boolean };

/** Refusals whose reason the copy names; the same send fails again. */
const FINAL: readonly ApiErrorCode[] = [
  "dm_not_allowed",
  "message_request_limit",
  "message_request_pending",
  "blocked",
  "dm_closed",
  "server_blocked",
];

/** Passing problems whose reason the copy names; a retry can work. */
const PASSING: readonly ApiErrorCode[] = [
  "upstream_unavailable",
  "upstream_quota",
  "unauthenticated",
  "csrf_invalid",
];

export function sendFailure(
  error: unknown,
  stage: SendStage,
  gif: boolean,
  now = new Date(),
): SendFailure {
  const fallback = translate(chat, generic[stage]);
  if (!(error instanceof ApiError)) return { text: fallback, retry: true };
  if (error.fields.gif === "invalid")
    return { text: translate(chat, "send.gifGone"), retry: false };
  if (error.fields.gif === "unavailable")
    return { text: translate(chat, "composer.gifsOff"), retry: false };
  // The hourly upload window: its wait can be most of an hour, so it is
  // named as a time of day (GEL-227).
  if (error.code === "rate_limited" && error.body.scope === "uploads") {
    const wait = error.retryAfter;
    const text =
      wait !== null && wait > 0
        ? translate(chat, "send.uploadRateLimitedWait", {
            time: formatTime(new Date(now.getTime() + wait * 1000)),
          })
        : translate(chat, "send.uploadRateLimited");
    return { text, retry: true };
  }
  // The quota day is the UTC date, on the server as here.
  if (error.code === "quota_exceeded") {
    const reset = new Date(now);
    reset.setUTCHours(24, 0, 0, 0);
    return {
      text: translate(chat, "send.quotaExceededAt", {
        time: formatTime(reset),
      }),
      retry: false,
    };
  }
  if (error.code === "rate_limited") {
    const wait = error.retryAfter;
    if (wait !== null && wait > 0) {
      const count = Math.ceil(wait);
      const text = gif
        ? translate(chat, "send.gifRateLimitedWait", { count })
        : translate(chat, "send.rateLimitedWait", { count });
      return { text, retry: true };
    }
    const text = translate(
      chat,
      gif ? "send.gifRateLimited" : "send.rateLimited",
    );
    return { text, retry: true };
  }
  if (error.code === "forbidden")
    return { text: translate(chat, "send.forbidden"), retry: false };
  // A deleted channel and lost access answer alike (on purpose).
  if (error.code === "not_found")
    return { text: translate(chat, "send.gone"), retry: false };
  if (error.code === "validation_failed") {
    if (error.fields.content === "too_long")
      return { text: translate(chat, "send.tooLong"), retry: false };
    const detail = Object.values(fieldMessages(error.fields));
    if (detail.length > 0) return { text: detail.join(" "), retry: false };
  }
  if (FINAL.includes(error.code))
    return { text: errorMessage(error.code), retry: false };
  if (PASSING.includes(error.code))
    return { text: errorMessage(error.code), retry: true };
  if (error.status >= 400 && error.status < 500)
    return {
      text: `${fallback} (${error.status} ${error.code})`,
      retry: true,
    };
  return { text: withReference(fallback, error), retry: true };
}

/** What becomes of a send that did not go through (GEL-306):
 * - `queued`: only the connection was missing; it goes by itself once there
 *   is one, with the same nonce;
 * - `uncertain`: the message may be saved, and the server cannot tell a
 *   repeat of it (before v0.18), so it is not sent again;
 * - `failed`: the server's answer is final. */
export type SendOutcome = "queued" | "uncertain" | "failed";

/** Gateway and proxy answers: the API itself did not answer. */
const NO_ANSWER_STATUS: readonly number[] = [408, 502, 503, 504];

export function sendOutcome(
  error: unknown,
  stage: SendStage,
  serverDedupes: boolean,
): SendOutcome {
  // The API's own answer about the GIF service comes before it saves
  // anything (`resolve_gif`), and waiting for the connection cannot help.
  const answered =
    error instanceof ApiError &&
    (error.code === "upstream_unavailable" || error.code === "upstream_quota");
  const lost =
    !answered &&
    error instanceof ApiError &&
    (error.status === 0 || NO_ANSWER_STATUS.includes(error.status));
  // A bind that left and got no clear answer may have saved the message.
  const unclear =
    stage === "bind" &&
    !answered &&
    (lost || !(error instanceof ApiError) || error.status >= 500);
  // A server before v0.18 could save it twice (remove in v0.19).
  if (unclear && !serverDedupes) return "uncertain";
  return lost ? "queued" : "failed";
}

/** The stage's text for a send whose answer was lost (it may have been
 * saved), with a server fault's reference. */
export function uncertainFailure(error: unknown, stage: SendStage): string {
  return withReference(translate(chat, generic[stage]), error);
}

function withReference(text: string, error: unknown): string {
  const reference = error instanceof ApiError ? shownReference(error) : null;
  return reference
    ? `${text} ${translate(chat, "send.reference", { reference })}`
    : text;
}

/**
 * Whether uploading the files the bind turned down again can help: yes
 * where they were lost (expired, gone, of the wrong size), no where the
 * server refused a file itself (`attachment_ids.<n>`: its content does not
 * match its type, or it has too many pixels).
 */
export function uploadRetryHelps(error: unknown): boolean {
  return !(
    error instanceof ApiError &&
    Object.keys(error.fields).some((field) =>
      /^attachment_ids\.\d+$/.test(field),
    )
  );
}
