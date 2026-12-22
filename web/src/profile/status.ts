// A person's status (GEL-285, GEL-111): an optional emoji and text, which
// end together. The server takes all three fields as one unit.

import type { ProfilePatch, User } from "../auth/types.ts";
import { translate } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { formatDate, formatTime } from "../i18n/format.ts";
import { minutesOf, type ModeDuration } from "../presence/mode.ts";

type Status = {
  status_text?: string | null | undefined;
  status_emoji?: string | null | undefined;
};

/** The status as shown: its emoji, then its text; `""` when none is set. */
export function statusLine({ status_text, status_emoji }: Status): string {
  return [status_emoji, status_text?.trim()].filter(Boolean).join(" ");
}

/** "Clear after": midnight here, one of the lengths a mute offers
 * (GEL-199), or never. `kept` keeps the end the saved status has. */
export type StatusEnd =
  "today" | Exclude<ModeDuration, "forever"> | "never" | "kept";

/** The status being edited. */
export type StatusDraft = { text: string; emoji: string; end: StatusEnd };

type SavedStatus = Pick<User, "status_text" | "status_emoji" | "status_until">;

/** The saved status to edit. One whose end has passed is none: the server
 * takes it away within seconds. A new one ends today unless changed, and
 * one that ends at the coming midnight shows "Heute" again. */
export function statusDraftOf(
  saved: SavedStatus,
  now = new Date(),
): StatusDraft {
  const until = saved.status_until ? Date.parse(saved.status_until) : null;
  if (until !== null && until <= now.getTime())
    return { text: "", emoji: "", end: "today" };
  const text = saved.status_text ?? "";
  const emoji = saved.status_emoji ?? "";
  if (until === nextMidnight(now).getTime())
    return { text, emoji, end: "today" };
  if (until !== null) return { text, emoji, end: "kept" };
  return { text, emoji, end: text || emoji ? "never" : "today" };
}

/** What the editor shows: the saved status, live, until something is
 * edited. An edit that keeps the saved end shows "Heute" once that end has
 * passed or is gone. */
export function openStatusDraft(
  edited: StatusDraft | undefined,
  saved: SavedStatus,
  now = new Date(),
): StatusDraft {
  if (!edited) return statusDraftOf(saved, now);
  const until = saved.status_until ? Date.parse(saved.status_until) : 0;
  return edited.end === "kept" && until <= now.getTime()
    ? { ...edited, end: "today" }
    : edited;
}

/** The next midnight on this device after `now`. */
export function nextMidnight(now: Date): Date {
  const midnight = new Date(now);
  midnight.setHours(24, 0, 0, 0);
  return midnight;
}

function untilOf(end: StatusEnd, saved: SavedStatus, now: Date): string | null {
  switch (end) {
    case "never":
      return null;
    case "kept":
      return saved.status_until ?? null;
    case "today":
      return nextMidnight(now).toISOString();
    default:
      return new Date(now.getTime() + minutesOf(end)! * 60_000).toISOString();
  }
}

/**
 * The status fields of a profile PATCH: all three while the draft differs
 * from the saved status, none while it does not. Removing text and emoji
 * removes the end too.
 */
export function statusPatch(
  draft: StatusDraft,
  saved: SavedStatus,
  now = new Date(),
): Pick<ProfilePatch, "status_text" | "status_emoji" | "status_until"> {
  const before = statusDraftOf(saved, now);
  const text = draft.text.trim();
  if (!text && !draft.emoji)
    return before.text || before.emoji
      ? { status_text: "", status_emoji: "", status_until: null }
      : {};
  if (
    text === before.text &&
    draft.emoji === before.emoji &&
    draft.end === before.end
  )
    return {};
  return {
    status_text: text,
    status_emoji: draft.emoji,
    status_until: untilOf(draft.end, saved, now),
  };
}

/** "Bis 18:30" today, "Bis Di., 09:00" on another day. */
export function untilLabel(until: string, now = new Date()): string {
  const end = new Date(until);
  const when =
    end.toDateString() === now.toDateString()
      ? formatTime(end)
      : `${formatDate(end, { weekday: "short" })}, ${formatTime(end)}`;
  return translate(shell, "status.end.kept", { when });
}
