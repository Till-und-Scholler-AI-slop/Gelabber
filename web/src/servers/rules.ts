// Client-side mirror of `backend/api/src/servers/validate.rs`.

import type { FieldCode } from "../api/client.ts";
import type { ChannelKind, ServerSafetyInput } from "./types.ts";

export const SERVER_NAME_MAX = 100;

const chars = (value: string): number => Array.from(value).length;
// eslint-disable-next-line no-control-regex
const CONTROL = /[\u0000-\u001f\u007f]/;

/** Server and category names. */
export function validateName(raw: string): FieldCode | null {
  const value = raw.trim();
  if (value.length === 0) return "required";
  if (chars(value) > SERVER_NAME_MAX) return "too_long";
  if (CONTROL.test(value)) return "invalid";
  return null;
}

/** Whether `typed` is the server's `name`, which deleting it and handing it
 * on ask for: as it is, capitals included, but for spaces at both ends. */
export function namesServer(typed: string, name: string): boolean {
  return typed.trim() === name.trim();
}

export const EMOJI_NAME_MAX = 32;

/** Most bots of one server (GEL-292). */
export const BOTS_MAX = 10;

/** Most webhooks of one channel, and of all channels of a server (GEL-337). */
export const WEBHOOKS_PER_CHANNEL = 10;
export const WEBHOOKS_PER_SERVER = 50;

/** How many emoji of its own a server holds (GEL-349). */
export const SERVER_EMOJI_MAX = 50;

/** The name of a server's own emoji (GEL-349), without its colons. */
export const validEmojiName = (name: string): boolean =>
  /^[A-Za-z0-9_]{2,32}$/.test(name);

/** The longest reason of a kick or ban, in characters (GEL-140). */
export const REASON_MAX = 500;

/** A kick's or ban's reason, as `audit::reason` checks it: optional,
 * trimmed, no control characters but line breaks and tabs. A report's
 * details (reports/rules.ts) are checked alike, with a `max` of their own. */
export function validateReason(
  raw: string,
  max = REASON_MAX,
): FieldCode | null {
  const value = raw.trim();
  if (chars(value) > max) return "too_long";
  // eslint-disable-next-line no-control-regex
  if (/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f-\u009f]/.test(value))
    return "invalid";
  return null;
}

/**
 * What the server will store for a text channel name: lower-case, spaces
 * and underscores become `-`, runs collapse, no `#`, no edge dashes. Shown
 * live under the input so nobody is surprised by the result.
 */
export function slugifyChannelName(raw: string): string {
  let out = "";
  let dash = true;
  for (const c of raw.trim()) {
    if (/\s/.test(c) || c === "_" || c === "-") {
      if (!dash) {
        out += "-";
        dash = true;
      }
    } else if (c === "#") {
      continue;
    } else {
      out += c.toLowerCase();
      dash = false;
    }
  }
  return out.replace(/-+$/, "");
}

/** A channel's name as the server stores what was typed. */
export const storedName = (raw: string, kind: ChannelKind): string =>
  kind === "voice" ? raw.trim() : slugifyChannelName(raw);

export function validateChannelName(
  raw: string,
  kind: ChannelKind,
): FieldCode | null {
  const base = validateName(raw);
  if (base) return base;
  if (kind !== "voice" && slugifyChannelName(raw).length === 0)
    return "invalid";
  return null;
}

export const ROLE_NAME_MAX = 32;

/** Names of the two fixed roles in both languages; no custom role takes one. */
export const RESERVED_ROLE_NAMES = [
  "Alle Mitglieder", // i18n-ok: compared, never shown
  "All members", // i18n-ok
  "Inhaber", // i18n-ok
  "Owner", // i18n-ok
] as const;

// Rust's `char::is_control`: C0, DEL and C1.
// eslint-disable-next-line no-control-regex
const ROLE_CONTROL = /[\u0000-\u001f\u007f-\u009f]/;

/**
 * Custom role names: trimmed, 1–32 characters, no control characters, not
 * a fixed role's name and not the name of another role (`others`), both
 * ignoring case.
 */
export function validateRoleName(
  raw: string,
  others: readonly string[] = [],
): FieldCode | null {
  const value = raw.trim();
  if (value.length === 0) return "required";
  if (chars(value) > ROLE_NAME_MAX) return "too_long";
  if (ROLE_CONTROL.test(value)) return "invalid";
  const lower = value.toLowerCase();
  if (
    [...RESERVED_ROLE_NAMES, ...others].some(
      (name) => name.toLowerCase() === lower,
    )
  )
    return "taken";
  return null;
}

/** Characters of a role's description (GEL-163). */
export const ROLE_DESCRIPTION_MAX = 100;

/** A role's description: one line, up to 100 characters; empty for none. */
export function validateRoleDescription(raw: string): FieldCode | null {
  const value = raw.trim();
  if (chars(value) > ROLE_DESCRIPTION_MAX) return "too_long";
  return ROLE_CONTROL.test(value) ? "invalid" : null;
}

/** The Safety form as typed (GEL-154): the limit as text, one word a
 * line; the waiting period and account age (GEL-157) as chosen. */
export type SafetyForm = {
  mention_limit: string;
  blocked_name_words: string;
  wait_minutes: ServerSafetyInput["wait_minutes"];
  min_account_age_days: ServerSafetyInput["min_account_age_days"];
};

export function safetyFormOf(safety: ServerSafetyInput): SafetyForm {
  return {
    mention_limit:
      safety.mention_limit === null ? "" : String(safety.mention_limit),
    blocked_name_words: safety.blocked_name_words.join("\n"),
    wait_minutes: safety.wait_minutes,
    min_account_age_days: safety.min_account_age_days,
  };
}

/**
 * What the Safety form saves, as `server_safety` stores it: the words
 * trimmed and lower-case, without empty lines or repeats, in order. Or the
 * codes of the fields that keep it from saving.
 */
export function safetyInput(
  form: SafetyForm,
):
  | { input: ServerSafetyInput; errors?: never }
  | { errors: Partial<Record<keyof SafetyForm, FieldCode>> } {
  const errors: Partial<Record<keyof SafetyForm, FieldCode>> = {};
  const limit = form.mention_limit.trim();
  const mention_limit = limit === "" ? null : Number(limit);
  if (
    mention_limit !== null &&
    !(/^\d+$/.test(limit) && mention_limit >= 5 && mention_limit <= 100)
  )
    errors.mention_limit = "invalid";
  const words = [
    ...new Set(
      form.blocked_name_words
        .split("\n")
        .map((word) => word.trim().toLowerCase())
        .filter((word) => word.length > 0),
    ),
  ];
  if (words.length > 100) errors.blocked_name_words = "too_many";
  else if (words.some((word) => chars(word) > 32))
    errors.blocked_name_words = "too_long";
  else if (words.some((word) => ROLE_CONTROL.test(word)))
    errors.blocked_name_words = "invalid";
  return Object.keys(errors).length > 0
    ? { errors }
    : {
        input: {
          mention_limit,
          blocked_name_words: words,
          wait_minutes: form.wait_minutes,
          min_account_age_days: form.min_account_age_days,
        },
      };
}

/** The user limit a voice channel's field holds: a number from 1 to 99,
 * `null` for a blank one, `undefined` for anything else. */
export function parseUserLimit(value: string): number | null | undefined {
  const text = value.trim();
  if (!text) return null;
  const limit = Number(text);
  return /^\d+$/.test(text) && limit >= 1 && limit <= 99 ? limit : undefined;
}
