// The due reminders of saved messages (GEL-120): a frame `bm` with a notice
// is announced like a direct message, also in the conversation on screen,
// where the message itself may be far up. What is missed shows as due in the
// "Saved" list.

import { filled } from "../api/shapes.ts";
import { notifiedName, personName } from "../components/personName.ts";
import { translate } from "../i18n/catalog.ts";
import { notifications } from "../i18n/catalogs/notifications.ts";
import {
  messageNotice,
  useMessageNotices,
  type MessageNotice,
  type NoticeDevice,
  type NoticeKind,
} from "../messages/messageNotices.ts";
import { dmNoticeDecision } from "../messages/notify.ts";
import type { AccountFrame } from "../ws/protocol.ts";

export type ReminderNotice = MessageNotice & {
  /** This reminder's own: its push has the same tag. */
  id: string;
};

/** The reminder a `bm` frame announces, or `null` without one this client
 * can show. */
export function reminderNotice(frame: AccountFrame): ReminderNotice | null {
  if (frame.op !== "bm" || frame.n === null || typeof frame.n !== "object")
    return null;
  const fields = frame.n as Record<string, unknown>;
  const notice = messageNotice(fields);
  return notice && filled(fields.id) ? { ...notice, id: fields.id } : null;
}

const sentence = (notice: ReminderNotice) =>
  translate(notifications, "reminder.sentence", {
    author: notifiedName(notice.from, personName(notice.from)),
  });

/** Title and text of its system notification, as the push has them
 * (backend/api/src/i18n/push.rs). */
export function reminderNotificationText(
  notice: ReminderNotice,
  hide: boolean,
): { title: string; body: string } {
  return hide
    ? { title: translate(notifications, "reminder.hidden"), body: "" }
    : { title: sentence(notice), body: notice.excerpt };
}

/** Whether it pops up, shows a system notification and plays the cue. */
export function reminderNoticeDecision(
  notice: ReminderNotice,
  device: NoticeDevice,
): { toast: boolean; desktop: boolean; sound: boolean } {
  return dmNoticeDecision({
    ...device,
    viewing: false,
    ageMs: device.now - Date.parse(notice.at),
  });
}

const REMINDERS: NoticeKind<ReminderNotice> = {
  name: "reminder",
  of: reminderNotice,
  decide: reminderNoticeDecision,
  sentence,
  text: reminderNotificationText,
  tag: (notice) => ({ channelId: notice.id, messageId: notice.id }),
  opensAtMessage: true,
};

/** Mounted once in the app shell. */
export const useReminderNoticeBridge = () => useMessageNotices(REMINDERS);
