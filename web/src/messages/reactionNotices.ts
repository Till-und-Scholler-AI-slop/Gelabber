// Reactions to the account's own messages (GEL-231). Whether a notice goes
// out is the server's call: the account's choice (in direct messages by
// default, everywhere, or never), blocks, mute and level, and at most one
// per message in ten minutes, counting the others. Its frame `rx` is
// announced here like a direct message (`dmNoticeDecision`): the
// popup, the system notification and the cue follow this device's
// switches, do not disturb, the conversation on screen and the account's
// choice to hide what notifications say.

import { filled } from "../api/shapes.ts";
import { notifiedName } from "../components/personName.ts";
import { translate } from "../i18n/catalog.ts";
import { notifications } from "../i18n/catalogs/notifications.ts";
import {
  messageNotice,
  useMessageNotices,
  type MessageNotice,
  type NoticeDevice,
  type NoticeKind,
} from "./messageNotices.ts";
import { dmNoticeDecision } from "./notify.ts";

/** A frame `rx`: `message` is the account's own that was reacted to, `from`
 * who did. */
export type ReactionNotice = MessageNotice & {
  /** The emoji just added. */
  emoji: string;
  /** How many others have a reaction on the message, the account and
   * `from` aside. */
  others: number;
};

/** The notice an `rx` frame carries, or `null` when it carries none this
 * client can show. */
export function reactionNotice(
  frame: Record<string, unknown>,
): ReactionNotice | null {
  const { emoji, others } = frame;
  const notice = messageNotice(frame);
  if (
    !notice ||
    !filled(emoji) ||
    typeof others !== "number" ||
    !Number.isInteger(others) ||
    others < 0
  )
    return null;
  return { ...notice, emoji, others };
}

/** "Ada and 3 others reacted with 👍 to your message": the title of the
 * system notification, and the popup's line of who. */
export function reactionSentence(
  notice: Pick<ReactionNotice, "from" | "emoji" | "others">,
): string {
  const params = {
    name: notifiedName(notice.from, notice.from.name),
    emoji: notice.emoji,
  };
  return notice.others === 0
    ? translate(notifications, "reaction.sentence", params)
    : translate(notifications, "reaction.sentenceOthers", {
        ...params,
        count: notice.others,
      });
}

/** Title and text of its system notification: the sentence, and the
 * message unless the account hides what notifications say. */
export function reactionNotificationText(
  notice: ReactionNotice,
  hide: boolean,
): { title: string; body: string } {
  return { title: reactionSentence(notice), body: hide ? "" : notice.excerpt };
}

/** Whether a notice pops up, shows a system notification and plays the
 * cue. */
export function reactionNoticeDecision(
  notice: ReactionNotice,
  { viewingChannelId, now, ...situation }: NoticeDevice,
): { toast: boolean; desktop: boolean; sound: boolean } {
  return dmNoticeDecision({
    ...situation,
    viewing: viewingChannelId === notice.channel,
    ageMs: now - Date.parse(notice.at),
  });
}

const REACTIONS: NoticeKind<ReactionNotice> = {
  name: "reaction",
  of: (frame) => (frame.op === "rx" ? reactionNotice(frame) : null),
  decide: reactionNoticeDecision,
  sentence: reactionSentence,
  text: reactionNotificationText,
  // One notification per message, apart from those of its conversation's
  // messages; a later notice replaces it.
  tag: (notice) => ({
    channelId: notice.message,
    messageId: `${notice.message}@${notice.at}`,
  }),
};

/** Mounted once in the app shell. */
export const useReactionNoticeBridge = () => useMessageNotices(REACTIONS);
