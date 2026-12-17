// The account's switches for notifications. `hide_content` (issue #268):
// notifications say only who wrote, not what or where, so a locked screen
// shows nothing more. The server sends Web Push that way (`new_message_from`
// in backend/api/src/i18n/push.rs); this module gives the page's own
// notifications the same text. `live_notices` (GEL-235): Live notices on
// the servers where no choice of their own is made (liveNotices.ts
// `liveWanted`).
import {
  useQuery,
  useQueryClient,
  type QueryClient,
  type QueryState,
} from "@tanstack/react-query";

import { api } from "../api/client.ts";
import { closeMessageNotifications } from "../pwa/notifications.ts";
import {
  scopeGeneration,
  stampHolds,
  useUserId,
  type ScopeStamp,
} from "../auth/scope.ts";
import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";

/** Where the account hears of reactions to its own messages (GEL-231):
 * nowhere, in direct messages, or everywhere. */
export type ReactionNotices = "off" | "dms" | "all";

export type NotificationPrivacy = {
  hide_content: boolean;
  reactions: ReactionNotices;
  /** Lives are announced on servers without a choice of their own, at the
   * level "all" (GEL-235). */
  live_notices: boolean;
};

/** A change: a field left out stays as the server has it. */
export type NotificationPrivacyChange = Partial<NotificationPrivacy>;

/** The answer of `GET` and `PUT`. */
type PrivacyAnswer = {
  hide_content: boolean;
  reactions?: unknown;
  live_notices?: unknown;
};

/** A server before v0.21 answers without `reactions` and `live_notices`:
 * its notices are those of the defaults, direct messages and Lives on
 * (remove in v0.22). */
function privacyOf(answer: PrivacyAnswer): NotificationPrivacy {
  const { reactions } = answer;
  return {
    hide_content: answer.hide_content,
    reactions: reactions === "off" || reactions === "all" ? reactions : "dms",
    live_notices: answer.live_notices !== false,
  };
}

export const privacyKey = (stamp: ScopeStamp) =>
  ["user", stamp.userId, stamp.generation, "notification-privacy"] as const;

export const getNotificationPrivacy = async (signal?: AbortSignal) =>
  privacyOf(await api<PrivacyAnswer>("/notification-privacy", { signal }));

export const putNotificationPrivacy = async (
  change: NotificationPrivacyChange,
) =>
  privacyOf(
    await api<PrivacyAnswer>("/notification-privacy", {
      method: "PUT",
      body: change,
    }),
  );

export function useNotificationPrivacy() {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    queryKey: privacyKey({ userId, generation }),
    queryFn: ({ signal }) => getNotificationPrivacy(signal),
    enabled: Boolean(userId),
    staleTime: 60_000,
  });
}

export function useChangeNotificationPrivacy() {
  const client = useQueryClient();
  const userId = useUserId();
  const generation = scopeGeneration();
  return async (change: NotificationPrivacyChange) => {
    const stamp = { userId, generation };
    const saved = await putNotificationPrivacy(change);
    if (stampHolds(stamp)) client.setQueryData(privacyKey(stamp), saved);
    // What is on screen already still shows the message: take it down.
    if (change.hide_content && saved.hide_content)
      void closeMessageNotifications({ user: userId });
    return saved;
  };
}

/** Another device (or tab) changed it: the gateway's `ns` says so. Once
 * it is on, what this device shows already goes, as in the window that
 * turned it on. */
export async function refreshNotificationPrivacy(
  client: QueryClient,
  stamp: ScopeStamp,
): Promise<void> {
  const key = privacyKey(stamp);
  const before = client.getQueryData<NotificationPrivacy>(key)?.hide_content;
  await client.invalidateQueries({ queryKey: key, exact: true });
  const now = client.getQueryData<NotificationPrivacy>(key)?.hide_content;
  if (now && !before && stampHolds(stamp))
    await closeMessageNotifications({ user: stamp.userId });
}

/**
 * Whether a notification must leave the message out, from what the query
 * knows. Unknown counts as hidden: not loaded yet (a phone app resuming in the
 * background), the last fetch failed, or another device changed it and the
 * answer is still on its way. A page notification that showed too much would
 * also replace the server's hidden push for the same message (`showPushed` in
 * public/sw.js).
 */
export function hidesContent(
  state:
    | Pick<QueryState<NotificationPrivacy>, "data" | "error" | "isInvalidated">
    | undefined,
): boolean {
  if (state?.error) return true;
  if (state?.isInvalidated) return true;
  return state?.data?.hide_content ?? true;
}

/** How many characters one part of a notification title keeps before the
 * ellipsis. */
export const TITLE_PART_MAX = 20;

/**
 * One part of a notification title (who wrote, the channel, the server),
 * cut after {@link TITLE_PART_MAX} characters with an ellipsis: where the
 * system shows the title on one line, a long name does not push the parts
 * after it out (GEL-201). The desktop app and the server cut the same way
 * (`title_part`).
 */
export function titlePart(text: string): string {
  const chars = Array.from(text);
  if (chars.length <= TITLE_PART_MAX) return text;
  return `${chars.slice(0, TITLE_PART_MAX).join("").trimEnd()}…`;
}

/**
 * Title and text of the page's own system notification for a new message
 * (`useMessageToasts`), from what the query cache knows about the switch.
 */
export function messageNotificationText(
  client: QueryClient,
  stamp: ScopeStamp,
  message: Omit<ShownMessage, "author"> & { author: string },
): NotificationText {
  return notificationText(
    hidesContent(client.getQueryState<NotificationPrivacy>(privacyKey(stamp))),
    { ...message, author: titlePart(message.author) },
  );
}

/** What a message's notification can say about it. */
export type ShownMessage = {
  /** Who wrote, cut already ({@link titlePart}). */
  author: string;
  /** A direct message: its author names the conversation. */
  dm: boolean;
  mentioned: boolean;
  /** Where, its parts already cut ({@link titlePart}): "#allgemein ·
   * Runde". Unused for a direct message. */
  label: string;
  preview: string;
};

export type NotificationText = {
  /** The title while the notification stands for one message. */
  title: string;
  body: string;
  /** The title once it stands for several, where the one above names a
   * single one: the place of a channel's messages, as they may come from
   * several people ("#allgemein · Runde"), or "Neue Nachrichten von Ada"
   * with the content hidden. Absent: `title` holds. */
  titleMany?: string;
  /** The text then, before the count that ends it: "Ada: Hallo" under a
   * place. Absent: `body` holds. */
  bodyMany?: string;
  /** The count is not said: the content is hidden, the text stays empty,
   * and the title says that several came (GEL-514, F14). */
  noCount?: boolean;
};

/**
 * Title and text of a message's notification (GEL-514). The desktop app
 * (`notification_text` in desktop/ui/src/platform/notify/rules.rs) and the
 * server's push (`Texts::of` in backend/api/src/push) say the same.
 *  - One message: a direct message is titled by its author, "Ada"; a
 *    channel's by author and place, "Ada · #allgemein · Runde"; a mention
 *    by the person only, "Ada hat dich erwähnt", with the place as the
 *    text's first line.
 *  - Several of a channel: titled by place, as they may come from several
 *    people, the latest one's author before its text, the count last
 *    (`countedBody` in pwa/notifications.ts).
 *  - Hidden: only who wrote, no text and no count.
 */
export function notificationText(
  hide: boolean,
  shown: ShownMessage,
): NotificationText {
  const { author, dm, mentioned, label, preview } = shown;
  if (hide)
    return {
      title: translate(chat, "notify.newMessageFrom", { author }),
      body: "",
      titleMany: translate(chat, "notify.newMessagesFrom", { author }),
      noCount: true,
    };
  if (dm) return { title: author, body: preview };
  const many = {
    titleMany: label,
    bodyMany: translate(chat, "notify.byAuthor", { author, preview }),
  };
  if (mentioned)
    return {
      title: translate(chat, "notify.mentionedTitle", { author }),
      body: `${label}\n${preview}`,
      ...many,
    };
  return { title: `${author} · ${label}`, body: preview, ...many };
}
