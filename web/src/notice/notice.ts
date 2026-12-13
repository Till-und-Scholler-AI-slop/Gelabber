// The operator's notice (GEL-308): a short note about maintenance or an
// outage that everyone signed in sees under the top bar until they close
// it. Every publish makes a new notice with a new id, so a changed notice
// shows again to whoever closed the one before.

import { ApiError, api } from "../api/client.ts";
import { reportMalformed } from "../api/wire.ts";
import { translate } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { formatDate, formatTime } from "../i18n/format.ts";
import type { Locale } from "../i18n/locale.ts";

export const NOTICE_KINDS = ["maintenance", "outage"] as const;
export type NoticeKind = (typeof NOTICE_KINDS)[number];

/** The active notice as the API sends it. Its texts are plain text. */
export type Notice = {
  readonly id: string;
  readonly kind: NoticeKind;
  readonly text_de: string;
  readonly text_en: string;
  readonly starts_at: string | null;
  readonly ends_at: string | null;
  readonly published_at: string;
};

const isText = (value: unknown): value is string =>
  typeof value === "string" && value !== "";

const isTime = (value: unknown): value is string =>
  typeof value === "string" && !Number.isNaN(Date.parse(value));

const isKind = (value: unknown): value is NoticeKind =>
  (NOTICE_KINDS as readonly unknown[]).includes(value);

/** The notice in `value`, or `null` for a shape this client cannot show. */
export function parseNotice(value: unknown): Notice | null {
  if (value === null || typeof value !== "object") return null;
  const raw = value as Record<string, unknown>;
  const starts = raw.starts_at ?? null;
  const ends = raw.ends_at ?? null;
  if (
    !isText(raw.id) ||
    !isKind(raw.kind) ||
    !isText(raw.text_de) ||
    !isText(raw.text_en) ||
    (starts !== null && !isTime(starts)) ||
    (ends !== null && !isTime(ends)) ||
    !isTime(raw.published_at)
  ) {
    reportMalformed("notice", value);
    return null;
  }
  return {
    id: raw.id,
    kind: raw.kind,
    text_de: raw.text_de,
    text_en: raw.text_en,
    starts_at: starts,
    ends_at: ends,
    published_at: raw.published_at,
  };
}

/**
 * `GET /api/notice`: the active notice, or `null` when there is none. A
 * server before v0.18 answers 404 (remove in v0.19), and a notice whose end
 * has passed on this device's clock is none either.
 */
export async function getNotice(signal?: AbortSignal): Promise<Notice | null> {
  let body: { notice?: unknown };
  try {
    body = await api<{ notice?: unknown }>("/notice", { signal });
  } catch (error) {
    if (error instanceof ApiError && error.status === 404) return null;
    throw error;
  }
  const notice = body?.notice == null ? null : parseNotice(body.notice);
  return notice && !noticeOver(notice, Date.now()) ? notice : null;
}

/** The text in the viewer's language. */
export function noticeText(notice: Notice, locale: Locale): string {
  return locale === "de" ? notice.text_de : notice.text_en;
}

const sameDay = (a: Date, b: Date) =>
  a.getFullYear() === b.getFullYear() &&
  a.getMonth() === b.getMonth() &&
  a.getDate() === b.getDate();

const DATE_AND_TIME: Intl.DateTimeFormatOptions = {
  dateStyle: "medium",
  timeStyle: "short",
};

/**
 * The banner's title, in the interface's language and the viewer's time
 * zone: when a scheduled maintenance runs, else what kind of notice it is.
 */
export function noticeTitle(notice: Notice): string {
  if (notice.kind !== "maintenance" || notice.starts_at === null)
    return translate(shell, `notice.kind.${notice.kind}`);
  const start = new Date(notice.starts_at);
  if (notice.ends_at === null)
    return translate(shell, "notice.scheduledFrom", {
      date: formatDate(start),
      start: formatTime(start),
    });
  const end = new Date(notice.ends_at);
  if (sameDay(start, end))
    return translate(shell, "notice.scheduledSameDay", {
      date: formatDate(start),
      start: formatTime(start),
      end: formatTime(end),
    });
  return translate(shell, "notice.scheduledSpan", {
    start: formatDate(start, DATE_AND_TIME),
    end: formatDate(end, DATE_AND_TIME),
  });
}

/** A notice whose end has passed shows no more, whatever the server says. */
export function noticeOver(notice: Notice, now: number): boolean {
  return notice.ends_at !== null && Date.parse(notice.ends_at) <= now;
}

/** Where this browser keeps the id of the notice it closed last. */
export const CLOSED_NOTICE_KEY = "gelabber.notice.closed";

/** The id of the notice closed last, or `null` (also without storage). */
export function closedNotice(): string | null {
  try {
    return localStorage.getItem(CLOSED_NOTICE_KEY);
  } catch {
    return null;
  }
}

/** Remembers that this notice was closed; without storage, for this page. */
export function closeNotice(id: string): void {
  try {
    localStorage.setItem(CLOSED_NOTICE_KEY, id);
  } catch {
    // Private mode or full: it stays closed until the page reloads.
  }
}
