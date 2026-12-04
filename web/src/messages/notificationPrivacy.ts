// One switch for the whole account (issue #268): notifications say only who
// wrote, not what or where, so a locked screen shows nothing more. The server
// sends Web Push that way (`new_message_from` in
// backend/api/src/i18n/push.rs); this module gives the page's own
// notifications the same text.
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

export type NotificationPrivacy = { hide_content: boolean };

export const privacyKey = (stamp: ScopeStamp) =>
  ["user", stamp.userId, stamp.generation, "notification-privacy"] as const;

export const getNotificationPrivacy = (signal?: AbortSignal) =>
  api<NotificationPrivacy>("/notification-privacy", { signal });

export const putNotificationPrivacy = (change: NotificationPrivacy) =>
  api<NotificationPrivacy>("/notification-privacy", {
    method: "PUT",
    body: change,
  });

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
  return async (change: NotificationPrivacy) => {
    const stamp = { userId, generation };
    const saved = await putNotificationPrivacy(change);
    if (stampHolds(stamp)) client.setQueryData(privacyKey(stamp), saved);
    // What is on screen already still shows the message: take it down.
    if (saved.hide_content) void closeMessageNotifications({ user: userId });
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
  message: {
    author: string;
    mentioned: boolean;
    /** Where, its parts already cut ({@link titlePart}). */
    label: string;
    preview: string;
  },
): NotificationText {
  const author = titlePart(message.author);
  return notificationText(
    hidesContent(client.getQueryState<NotificationPrivacy>(privacyKey(stamp))),
    {
      title: message.mentioned
        ? translate(chat, "notify.mentionedTitle", {
            author,
            label: message.label,
          })
        : `${author} · ${message.label}`,
      body: message.preview,
      author,
    },
  );
}

export type NotificationText = {
  title: string;
  body: string;
  /** The title once the notification stands for several messages, where
   * the one above names a single one ("Neue Nachrichten von Ada"). */
  titleMany?: string;
};

/** Title and text of a notification, without the message when it hides it. */
export function notificationText(
  hide: boolean,
  shown: { title: string; body: string; author: string },
): NotificationText {
  if (!hide) return { title: shown.title, body: shown.body };
  return {
    title: translate(chat, "notify.newMessageFrom", { author: shown.author }),
    body: "",
    titleMany: translate(chat, "notify.newMessagesFrom", {
      author: shown.author,
    }),
  };
}
