import { api } from "../api/client.ts";
import { sideViewKeys } from "./sideViews.ts";
import { wholeMessage } from "./api.ts";
import { stampHolds, type ScopeStamp } from "../auth/scope.ts";
import { notifyError } from "../components/toasts.ts";
import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import type { QueryClient, InfiniteData } from "@tanstack/react-query";
import { applyMessageEdited, messageKeys } from "./queries.ts";
import { newerMessage } from "./pages.ts";
import { type Message, type Reaction } from "./types.ts";
import type { MentionMember } from "./mentions.ts";

export type ReactionIntent = {
  emoji: string;
  add: boolean;
  scope: ScopeStamp;
};

/** A moderator taking `emoji` off a message (GEL-149): the reaction of
 *  `of`, or everyone's when `of` is `null`. */
export type ReactionRemoval = {
  emoji: string;
  of: string | null;
  scope: ScopeStamp;
};

/** Only the current user's votes and removal are optimistic; content and
 *  other votes stay live. */
export function displayedReactions(
  reactions: Reaction[],
  userId: string,
  votes: readonly ReactionIntent[] = [],
  removal?: ReactionRemoval,
): Reaction[] {
  const result = reactions.map((reaction) => ({
    ...reaction,
    user_ids: [...new Set(reaction.user_ids)],
  }));
  for (const { emoji, add, scope } of votes) {
    if (scope.userId !== userId) continue;
    let row = result.find((reaction) => reaction.emoji === emoji);
    if (!row && add) {
      row = { emoji, user_ids: [] };
      result.push(row);
    }
    if (row) {
      row.user_ids = row.user_ids.filter((id) => id !== userId);
      if (add) row.user_ids.push(userId);
    }
  }
  if (removal && removal.scope.userId === userId) {
    const { emoji, of } = removal;
    const row = result.find((reaction) => reaction.emoji === emoji);
    if (row)
      row.user_ids = row.user_ids.filter((id) => of !== null && id !== of);
  }
  return result.filter((reaction) => reaction.user_ids.length > 0);
}

/** Who reacted, for the chip's tooltip: "Rafi, Lena und 3 weitere". The
 *  viewer is "du"; someone no longer listed is left to the count. */
export function reactorNames(
  userIds: readonly string[],
  nameOf: (id: string) => string | undefined,
  me: string,
): string {
  const shown = 3;
  const names = userIds.flatMap((id) => {
    const name = id === me ? translate(chat, "reactions.you") : nameOf(id);
    return name ? [name] : [];
  });
  const rest = userIds.length - Math.min(names.length, shown);
  const listed = names.slice(0, shown);
  if (listed.length === 0) return "";
  if (rest > 0)
    return translate(chat, "reactions.namesAndMore", {
      names: listed.join(", "),
      rest,
    });
  if (listed.length === 1) return listed[0]!;
  return translate(chat, "reactions.namesAnd", {
    names: listed.slice(0, -1).join(", "),
    last: listed.at(-1)!,
  });
}

/** One entry of "View reactions" (GEL-100). Without a `member` it is
 *  someone who left or deleted their account. */
export type Reactor = { id: string; member: MentionMember | undefined };

/** Who reacted, for the full list. */
export function reactorsOf(
  userIds: readonly string[],
  members: readonly MentionMember[],
): Reactor[] {
  const byId = new Map(members.map((member) => [member.id, member]));
  return userIds.map((id) => ({ id, member: byId.get(id) }));
}

const reactionKey = (messageId: string) => ["reaction", messageId];

/** The viewer's votes on one message that are on their way. */
export const votesOnTheWay = (messageId: string) => ({
  mutationKey: reactionKey(messageId),
  status: "pending" as const,
});

/** The vote of one of `votesOnTheWay`; none of an earlier session's. */
export function voteOf(state: {
  variables: unknown;
}): ReactionIntent | undefined {
  const vote = state.variables as ReactionIntent | undefined;
  return vote && stampHolds(vote.scope) ? vote : undefined;
}

/** Whether `userId`'s reaction is on the message, once the votes on their
 * way are through. */
export function hasReacted(
  client: QueryClient,
  message: Message,
  emoji: string,
  userId: string,
): boolean {
  const vote = client
    .getMutationCache()
    .findAll(votesOnTheWay(message.id))
    .map((mutation) => voteOf(mutation.state))
    .findLast((vote) => vote?.emoji === emoji);
  if (vote) return vote.add;
  const given = message.reactions.find((reaction) => reaction.emoji === emoji);
  return given?.user_ids.includes(userId) ?? false;
}

export function reactionMutationOptions(
  client: QueryClient,
  channelId: string,
  messageId: string,
) {
  return {
    mutationKey: reactionKey(messageId),
    mutationFn: async (intent: ReactionIntent) => {
      if (!stampHolds(intent.scope) || messageId.startsWith("tmp:"))
        throw new DOMException("Session changed", "AbortError");
      return api<unknown>(
        `/messages/${messageId}/reactions/${encodeURIComponent(intent.emoji)}`,
        {
          method: intent.add ? "PUT" : "DELETE",
        },
      ).then(wholeMessage);
    },
    ...answered(client, channelId, "reactions.notSaved"),
  };
}

/** Adds my reaction from outside the message's row. */
export function addReaction(
  client: QueryClient,
  message: Message,
  emoji: string,
  scope: ScopeStamp,
): void {
  // A failure is said and the messages are read again (`answered`).
  client
    .getMutationCache()
    .build(
      client,
      reactionMutationOptions(client, message.channel_id, message.id),
    )
    .execute({ emoji, add: true, scope })
    .catch(() => {});
}

/** A moderator's removal (`manage_messages`, GEL-149). */
export function removalMutationOptions(
  client: QueryClient,
  channelId: string,
  messageId: string,
) {
  return {
    mutationFn: async (removal: ReactionRemoval) => {
      if (!stampHolds(removal.scope) || messageId.startsWith("tmp:"))
        throw new DOMException("Session changed", "AbortError");
      const path = `/messages/${messageId}/reactions/${encodeURIComponent(removal.emoji)}`;
      return api<unknown>(
        removal.of === null
          ? `${path}/all`
          : `${path}/users/${encodeURIComponent(removal.of)}`,
        { method: "DELETE" },
      ).then(wholeMessage);
    },
    ...answered(client, channelId, "reactions.notRemoved"),
  };
}

/** What the answer to a reaction, its removal or a poll's vote does to the
 *  cache: the message replaces its older revisions; a failure says `failed`
 *  and reloads. */
export function answered(
  client: QueryClient,
  channelId: string,
  failed:
    | "reactions.notSaved"
    | "reactions.notRemoved"
    | "poll.voteFailed"
    | "poll.endFailed",
) {
  return {
    onSuccess: (message: Message, { scope }: { scope: ScopeStamp }) => {
      if (stampHolds(scope)) {
        applyMessageEdited(
          client,
          scope.userId,
          scope.generation,
          channelId,
          message,
        );
        const update = (row: Message) =>
          row.id === message.id ? newerMessage(row, message) : row;
        for (const queryKey of sideViewKeys(scope, channelId))
          client.setQueriesData<InfiniteData<{ messages: Message[] }>>(
            { queryKey },
            (data) =>
              data && {
                ...data,
                pages: data.pages.map((page) => ({
                  ...page,
                  messages: page.messages.map(update),
                })),
              },
          );
      }
    },
    onError: (error: Error, { scope }: { scope: ScopeStamp }) => {
      if (!stampHolds(scope)) return;
      // The message, its conversation or your access to it is gone.
      notifyError(
        error,
        translate(chat, failed),
        translate(chat, "reactions.gone"),
      );
      void client.invalidateQueries({
        queryKey: messageKeys.channel(
          scope.userId,
          scope.generation,
          channelId,
        ),
      });
    },
    retry: false as const,
  };
}
