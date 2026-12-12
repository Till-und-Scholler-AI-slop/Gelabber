// The operator's notice (GEL-308): the form's values, its own checks, the
// request it makes, the copy for its field errors, and removing the notice.
// Kept apart from the page so tests can call them directly.

import type { FieldErrors } from "../api/client.ts";
import { translate } from "../i18n/catalog.ts";
import { operator } from "../i18n/catalogs/operator.ts";
import type { Notice, NoticeKind } from "../notice/notice.ts";
import * as remote from "./api.ts";
import { askThenRun } from "./serverActions.tsx";
import type { NoticeInput } from "./types.ts";

/** The longest text, per language, that the API takes. */
export const NOTICE_TEXT_MAX = 500;

/** The form as typed; times as a `datetime-local` field holds them. */
export type NoticeForm = {
  kind: NoticeKind;
  text_de: string;
  text_en: string;
  starts_at: string;
  ends_at: string;
};

const pad = (value: number) => String(value).padStart(2, "0");

/** An instant as a `datetime-local` value, in this device's time zone. */
export function localDateTime(iso: string | null): string {
  if (iso === null) return "";
  const at = new Date(iso);
  return `${at.getFullYear()}-${pad(at.getMonth() + 1)}-${pad(at.getDate())}T${pad(at.getHours())}:${pad(at.getMinutes())}`;
}

/** A `datetime-local` value as RFC 3339 in UTC; `null` when empty or not
 * a time. */
function instant(local: string): string | null {
  if (!local) return null;
  const at = new Date(local);
  return Number.isNaN(at.getTime()) ? null : at.toISOString();
}

/** The form for a new notice, or to change the active one. */
export function noticeForm(notice: Notice | null): NoticeForm {
  return {
    kind: notice?.kind ?? "maintenance",
    text_de: notice?.text_de ?? "",
    text_en: notice?.text_en ?? "",
    starts_at: localDateTime(notice?.starts_at ?? null),
    ends_at: localDateTime(notice?.ends_at ?? null),
  };
}

/** What `PUT /api/operator/notice` gets from the form. */
export function noticeInput(form: NoticeForm): NoticeInput {
  return {
    kind: form.kind,
    text_de: form.text_de.trim(),
    text_en: form.text_en.trim(),
    starts_at: instant(form.starts_at),
    ends_at: instant(form.ends_at),
  };
}

const characters = (text: string) => Array.from(text.trim()).length;

/** The form's own checks before it asks, by the API's field names. */
export function checkNoticeForm(form: NoticeForm, now: number): FieldErrors {
  const errors: FieldErrors = {};
  for (const field of ["text_de", "text_en"] as const) {
    const length = characters(form[field]);
    if (length === 0) errors[field] = "required";
    else if (length > NOTICE_TEXT_MAX) errors[field] = "too_long";
  }
  const input = noticeInput(form);
  if (form.starts_at && input.starts_at === null) errors.starts_at = "invalid";
  if (form.ends_at) {
    const ends = input.ends_at === null ? NaN : Date.parse(input.ends_at);
    const starts =
      input.starts_at === null ? -Infinity : Date.parse(input.starts_at);
    if (!(ends > now && ends > starts)) errors.ends_at = "invalid";
  }
  return errors;
}

/** Inline copy for the form's field errors, from the API or the checks. */
export function noticeFieldMessages(
  fields: FieldErrors,
): Record<string, string> {
  const out: Record<string, string> = {};
  for (const [field, code] of Object.entries(fields)) {
    if (!code) continue;
    if (field === "text_de" || field === "text_en")
      out[field] =
        code === "too_long"
          ? translate(operator, "notice.error.tooLong", {
              max: NOTICE_TEXT_MAX,
            })
          : code === "invalid"
            ? translate(operator, "notice.error.textInvalid")
            : translate(operator, "notice.error.textRequired");
    else if (field === "kind")
      out.kind = translate(operator, "notice.error.kind");
    else if (field === "starts_at")
      out.starts_at = translate(operator, "notice.error.startsAt");
    else if (field === "ends_at")
      out.ends_at = translate(operator, "notice.error.endsAt");
  }
  return out;
}

/** Asks, then removes the active notice; `refresh` reads it again after. */
export function removeNotice(refresh: () => void) {
  const failed = translate(operator, "toasts.noticeRemoveFailed");
  return askThenRun({
    title: translate(operator, "dialogs.removeNoticeTitle"),
    message: translate(operator, "dialogs.removeNoticeMessage"),
    confirmLabel: translate(operator, "notice.remove"),
    run: () => remote.removeNotice(),
    done: translate(operator, "toasts.noticeRemoved"),
    failed,
    gone: failed,
    refresh,
  });
}
