import { afterEach, describe, expect, it } from "vitest";

import { ApiError, type FieldErrors } from "../api/client.ts";
import { errorMessage, fieldMessage } from "../auth/rules.ts";
import { formatTime, formatUntil } from "../i18n/format.ts";
import { setLocale } from "../i18n/locale.ts";
import { sendFailure, sendOutcome, uploadRetryHelps } from "./sendFailure.ts";

/** The row's text alone. */
const sendFailureText = (...args: Parameters<typeof sendFailure>) =>
  sendFailure(...args).text;

const refused = (
  status: number,
  code: ConstructorParameters<typeof ApiError>[0],
  fields: FieldErrors = {},
  retryAfter: number | null = null,
) => new ApiError(code, status, "server text", fields, retryAfter);

describe("sendFailure (#581)", () => {
  afterEach(() => setLocale("de", { persist: false }));

  it("says a GIF is gone instead of the generic bind text", () => {
    setLocale("en", { persist: false });
    const error = refused(422, "validation_failed", { gif: "invalid" });
    expect(sendFailureText(error, "bind", true)).toBe(
      "This GIF is no longer available.",
    );
    setLocale("de", { persist: false });
    expect(sendFailureText(error, "bind", true)).toBe(
      "Dieses GIF ist nicht mehr verfügbar.",
    );
  });

  it("says GIFs are off when the server has none", () => {
    setLocale("en", { persist: false });
    expect(
      sendFailureText(
        refused(422, "validation_failed", { gif: "unavailable" }),
        "bind",
        true,
      ),
    ).toBe("GIFs are switched off on this instance.");
  });

  // GEL-113: a send while the server refuses it for a timeout.
  it("names the end of a timeout, and the generic line without one", () => {
    const until = new Date(Date.now() + 60 * 60_000).toISOString();
    const timedOut = (body: Record<string, unknown>) =>
      new ApiError("timed_out", 403, "server text", {}, null, body);
    expect(sendFailure(timedOut({ until }), "bind", false)).toEqual({
      text: `Du hast eine Auszeit bis ${formatUntil(until)}.`,
      retry: true,
    });
    expect(sendFailureText(timedOut({}), "bind", false)).toBe(
      "Du hast auf diesem Server eine Auszeit.",
    );
  });

  // GEL-157: a send while the server refuses it for a waiting period.
  it("says how long a new member still waits, and the generic line without it", () => {
    const until = new Date(Date.now() + 10 * 60_000).toISOString();
    const waiting = (body: Record<string, unknown>) =>
      new ApiError("waiting_period", 403, "server text", {}, null, body);
    expect(sendFailure(waiting({ until }), "bind", false)).toEqual({
      text: "Du kannst in 10 Minuten schreiben.",
      retry: true,
    });
    expect(sendFailureText(waiting({}), "bind", false)).toBe(
      "Du kannst auf diesem Server bald schreiben.",
    );
  });

  // GEL-160: the rules came while the message was written.
  it("asks for the rules first, and sends again after", () => {
    const refusal = new ApiError("rules_not_accepted", 403, "server text", {});
    expect(sendFailure(refusal, "bind", false)).toEqual({
      text: "Akzeptiere die Regeln, um mitzumachen.",
      retry: true,
    });
  });

  it("names the wait on a 429, for GIFs and for other sends", () => {
    setLocale("en", { persist: false });
    expect(
      sendFailureText(refused(429, "rate_limited", {}, 42), "bind", true),
    ).toBe("Too many GIFs. Try again in 42 seconds.");
    expect(
      sendFailureText(refused(429, "rate_limited", {}, 1), "bind", false),
    ).toBe("Too many messages. Try again in 1 second.");
    expect(
      sendFailureText(refused(429, "rate_limited"), "presign", false),
    ).toBe("Too many messages. Wait a moment.");
    expect(sendFailureText(refused(429, "rate_limited"), "bind", true)).toBe(
      "Too many GIFs. Wait a moment.",
    );
  });

  it("says sending is not allowed on a 403", () => {
    setLocale("en", { persist: false });
    expect(sendFailureText(refused(403, "forbidden"), "bind", false)).toBe(
      "You can't send messages here.",
    );
  });

  it("keeps the generic text with status and code for other refusals", () => {
    setLocale("en", { persist: false });
    expect(sendFailure(refused(409, "theme_conflict"), "bind", false)).toEqual({
      text: "Saving the message failed. (409 theme_conflict)",
      retry: true,
    });
    expect(sendFailure(refused(400, "bad_request"), "presign", false)).toEqual({
      text: "Preparing the upload failed. (400 bad_request)",
      retry: true,
    });
  });

  it("keeps the generic text without a server answer", () => {
    setLocale("en", { persist: false });
    expect(sendFailureText(new Error("offline"), "bind", true)).toBe(
      "Saving the message failed.",
    );
    expect(sendFailureText(null, "upload", false)).toBe("File upload failed.");
  });
});

const fault = (
  status: number,
  code: ConstructorParameters<typeof ApiError>[0],
  requestId?: string,
) =>
  new ApiError(
    code,
    status,
    "server text",
    {},
    null,
    requestId ? { request_id: requestId } : {},
  );

describe("sendFailure: reason and retry (GEL-216)", () => {
  afterEach(() => setLocale("de", { persist: false }));

  it("offers no retry for a GIF that is gone or GIFs that are off", () => {
    for (const gif of ["invalid", "unavailable"] as const)
      expect(
        sendFailure(refused(422, "validation_failed", { gif }), "bind", true)
          .retry,
      ).toBe(false);
  });

  it("offers the retry after a rate limit", () => {
    expect(sendFailure(refused(429, "rate_limited"), "bind", false)).toEqual({
      text: "Zu viele Nachrichten. Warte einen Moment.",
      retry: true,
    });
  });

  it("offers no retry where sending is not allowed", () => {
    expect(sendFailure(refused(403, "forbidden"), "bind", false)).toEqual({
      text: "Du darfst hier keine Nachrichten senden.",
      retry: false,
    });
  });

  it("says the channel is gone or out of reach on a 404", () => {
    expect(sendFailure(refused(404, "not_found"), "presign", false)).toEqual({
      text: "Diesen Kanal oder diese Unterhaltung gibt es nicht mehr, oder du hast keinen Zugriff mehr.",
      retry: false,
    });
    setLocale("en", { persist: false });
    expect(sendFailure(refused(404, "not_found"), "bind", false).text).toBe(
      "This channel or conversation no longer exists, or you no longer have access to it.",
    );
  });

  it("says when the daily upload quota resets: the next UTC midnight", () => {
    setLocale("en", { persist: false });
    const now = new Date("2026-12-10T18:30:00Z");
    const reset = formatTime(new Date("2026-12-11T00:00:00Z"));
    expect(
      sendFailure(refused(429, "quota_exceeded"), "presign", false, now),
    ).toEqual({
      text: `Daily upload limit reached. It resets at ${reset}.`,
      retry: false,
    });
  });

  it("names the upload limit with the time it frees up, not seconds", () => {
    setLocale("en", { persist: false });
    const now = new Date("2026-12-10T18:30:00Z");
    const uploads = (retryAfter: number | null) =>
      new ApiError("rate_limited", 429, "server text", {}, retryAfter, {
        error: "rate_limited",
        scope: "uploads",
      });
    const at = formatTime(new Date("2026-12-10T19:15:00Z"));
    expect(sendFailure(uploads(2700), "presign", false, now)).toEqual({
      text: `Upload limit reached. Try again at ${at}.`,
      retry: true,
    });
    expect(sendFailureText(uploads(null), "presign", false, now)).toBe(
      "Upload limit reached. Try again later.",
    );
    setLocale("de", { persist: false });
    expect(sendFailureText(uploads(2700), "presign", false, now)).toBe(
      `Upload-Limit erreicht. Versuch es um ${formatTime(new Date("2026-12-10T19:15:00Z"))} noch mal.`,
    );
  });

  it("says a message is too long", () => {
    const error = refused(422, "validation_failed", { content: "too_long" });
    expect(sendFailure(error, "bind", false)).toEqual({
      text: "Die Nachricht ist zu lang.",
      retry: false,
    });
    setLocale("en", { persist: false });
    expect(sendFailure(error, "bind", false).text).toBe(
      "The message is too long.",
    );
  });

  it("names the other fields the server refused", () => {
    expect(
      sendFailure(
        refused(422, "validation_failed", {
          attachment_ids: "too_long",
          content: "invalid",
        }),
        "bind",
        false,
      ),
    ).toEqual({
      text: `${fieldMessage("attachment_ids", "too_long")} ${fieldMessage("content", "invalid")}`,
      retry: false,
    });
  });

  it("names the reason of a conversation that refuses the message", () => {
    for (const code of [
      "dm_not_allowed",
      "message_request_limit",
      "message_request_pending",
      "blocked",
      "dm_closed",
      "server_blocked",
    ] as const)
      expect(sendFailure(refused(403, code), "bind", false)).toEqual({
        text: errorMessage(code),
        retry: false,
      });
  });

  // GEL-318: what a message request refuses, in words, with no retry.
  it("names what a message request refuses", () => {
    for (const [field, code, text] of [
      [
        "content",
        "request_link",
        "In einer Nachrichtenanfrage gehen keine Links. Erst wenn sie angenommen ist.",
      ],
      [
        "content",
        "request_mention",
        "In einer Nachrichtenanfrage gehen keine Erwähnungen.",
      ],
      [
        "gif",
        "request_text_only",
        "In einer Nachrichtenanfrage geht nur Text, keine Dateien oder GIFs.",
      ],
      [
        "attachment_ids",
        "request_text_only",
        "In einer Nachrichtenanfrage geht nur Text, keine Dateien oder GIFs.",
      ],
    ] as const)
      expect(
        sendFailure(
          refused(422, "validation_failed", { [field]: code }),
          "bind",
          field === "gif",
        ),
      ).toEqual({ text, retry: false });
    expect(
      sendFailure(refused(409, "message_request_limit"), "bind", false),
    ).toEqual({
      text: "Mehr Nachrichten gehen erst, wenn die Anfrage angenommen ist.",
      retry: false,
    });
  });

  it("names a passing problem and offers the retry", () => {
    for (const [status, code] of [
      [502, "upstream_unavailable"],
      [503, "upstream_quota"],
      [401, "unauthenticated"],
      [403, "csrf_invalid"],
    ] as const)
      expect(sendFailure(refused(status, code), "bind", true)).toEqual({
        text: errorMessage(code),
        retry: true,
      });
  });

  it("names a server fault's reference", () => {
    expect(
      sendFailure(fault(500, "internal", "0123456789abcdef"), "upload", false),
    ).toEqual({
      text: "Dateiübertragung fehlgeschlagen. Referenz: 0123456789abcdef",
      retry: true,
    });
    setLocale("en", { persist: false });
    expect(
      sendFailure(fault(500, "internal", "0123456789abcdef"), "presign", false)
        .text,
    ).toBe("Preparing the upload failed. Reference: 0123456789abcdef");
  });

  it("keeps the stage's text without an answer or a reference", () => {
    for (const error of [
      fault(500, "internal"),
      new ApiError("network", 0, "x"),
      new Error("offline"),
      null,
    ])
      expect(sendFailure(error, "upload", false)).toEqual({
        text: "Dateiübertragung fehlgeschlagen.",
        retry: true,
      });
  });

  it("offers a new upload only where the files were lost, not refused", () => {
    // Expired, gone or of the wrong size: uploading again can work.
    expect(
      uploadRetryHelps(
        refused(422, "validation_failed", { attachment_ids: "invalid" }),
      ),
    ).toBe(true);
    expect(
      uploadRetryHelps(refused(422, "validation_failed", { size: "invalid" })),
    ).toBe(true);
    // The file itself was refused: the same file fails again.
    expect(
      uploadRetryHelps(
        refused(422, "validation_failed", { "attachment_ids.1": "mismatch" }),
      ),
    ).toBe(false);
    expect(
      uploadRetryHelps(
        refused(422, "validation_failed", { "attachment_ids.0": "too_long" }),
      ),
    ).toBe(false);
  });
});

// GEL-306: what the connection alone kept from going out goes by itself
// later; what the server refused stays refused.
describe("sendOutcome", () => {
  const network = new ApiError("network", 0, "Network error.");
  const timeout = new ApiError("timeout", 0, "Request timed out.");

  // A bind among them too: the server answers its nonce again with the
  // message it saved, should the lost answer have hidden that it did.
  it("queues a send that got no answer from the API", () => {
    for (const error of [
      network,
      timeout,
      refused(408, "internal"),
      refused(502, "internal"),
      refused(503, "internal"),
      refused(504, "internal"),
    ])
      expect(sendOutcome(error)).toBe("queued");
  });

  it("calls a server fault or an unreadable answer final", () => {
    expect(sendOutcome(refused(500, "internal"))).toBe("failed");
    expect(sendOutcome(new Error("garbled"))).toBe("failed");
  });

  it.each([
    refused(403, "forbidden"),
    refused(403, "blocked"),
    refused(422, "validation_failed", { content: "too_long" }),
    refused(429, "rate_limited"),
    refused(404, "not_found"),
    refused(502, "upstream_unavailable"),
    refused(503, "upstream_quota"),
  ])("never queues the answer $status $code", (error) => {
    expect(sendOutcome(error)).toBe("failed");
  });
});
