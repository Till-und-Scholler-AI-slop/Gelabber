// Forwarding a message (GEL-151): where it may go, and the sends.

import type { QueryClient } from "@tanstack/react-query";

import type { ScopeStamp } from "../auth/scope.ts";
import { stampHolds } from "../auth/scope.ts";
import {
  switchEntries,
  type SwitchEntry,
  type SwitchTarget,
} from "../components/quickSwitch.ts";
import { countRequestSend } from "../dms/queries.ts";
import type { Conversation as Listed } from "../dms/types.ts";
import { randomUuid } from "../lib/uuid.ts";
import { can } from "../servers/permissions.ts";
import { talksIn } from "../servers/roles.ts";
import { activeHold } from "../servers/timeout.ts";
import type { Server, ServerDetail } from "../servers/types.ts";
import { createMessage, forwardMessage } from "./api.ts";
import { applyMessageCreated } from "./queries.ts";
import { refreshChatWorkflows } from "./readState.ts";
import { sendFailure } from "./sendFailure.ts";
import type { Message } from "./types.ts";

/** Conversations one message goes to at a time. */
export const MAX_FORWARD_TARGETS = 5;

/** A conversation to forward into. */
export type Conversation = SwitchEntry & {
  target: Extract<SwitchTarget, { channelId: string }>;
};

export const conversationTitle = ({ kind, label }: Conversation): string =>
  kind === "text" ? `#${label}` : label;

const NO_BADGES = new Map<string, never>();

/**
 * The conversations the user writes in, and sends files in if `files`, the
 * one with the newest message first; a message request only if `textOnly`.
 * `latest` is each one's newest message by its order.
 */
export function forwardConversations({
  servers,
  details,
  dms,
  latest,
  userId,
  files,
  textOnly,
}: {
  servers: readonly Server[];
  details: readonly ServerDetail[];
  dms: readonly Listed[];
  latest: ReadonlyMap<string, number>;
  userId: string;
  files: boolean;
  textOnly: boolean;
}): Conversation[] {
  const writable = new Set<string>();
  for (const dm of dms)
    if (
      dm.kind === "group" ||
      (!dm.blocked &&
        !dm.peer.deleted &&
        (!dm.request ||
          (!dm.request.incoming && dm.request.remaining > 0 && textOnly)))
    )
      writable.add(dm.id);
  for (const server of details) {
    if (
      !can(server, "send_messages") ||
      (files && !can(server, "send_files")) ||
      activeHold(server)
    )
      continue;
    for (const channel of server.channels)
      if (
        channel.kind === "voice" ||
        // A forum takes posts, no messages.
        (channel.kind === "text" && talksIn(server, userId, channel).talks)
      )
        writable.add(channel.id);
  }
  const order = (entry: Conversation) =>
    latest.get(entry.target.channelId) ?? -1;
  return switchEntries({
    servers,
    details,
    dms,
    badges: NO_BADGES,
    current: undefined,
    unread: false,
    viewer: userId,
  })
    .filter(
      (entry): entry is Conversation =>
        "channelId" in entry.target && writable.has(entry.target.channelId),
    )
    .sort((a, b) => order(b) - order(a));
}

/** One target's two sends. Its nonces stay for every try, so one whose
 * answer was lost is not sent twice. */
export type Delivery = {
  channelId: string;
  nonce: string;
  commentNonce: string;
  /** The message is there; the comment may not be. */
  forwarded: boolean;
  /** Why the last try failed. */
  error: string | null;
};

export const newDelivery = (channelId: string): Delivery => ({
  channelId,
  nonce: randomUuid(),
  commentNonce: randomUuid(),
  forwarded: false,
  error: null,
});

/** Sends what is missing of `delivery`: the message, then the comment. Null
 * once all of it is there, else what is left, with the reason. */
export async function deliver(
  client: QueryClient,
  stamp: ScopeStamp | undefined,
  messageId: string,
  comment: string,
  delivery: Delivery,
): Promise<Delivery | null> {
  const { channelId } = delivery;
  const taken = (message: Message) => {
    if (!stampHolds(stamp)) return;
    countRequestSend(client, stamp, channelId);
    applyMessageCreated(
      client,
      stamp.userId,
      stamp.generation,
      channelId,
      message,
    );
  };
  let { forwarded } = delivery;
  try {
    if (!forwarded) {
      taken(await forwardMessage(channelId, messageId, delivery.nonce));
      forwarded = true;
    }
    if (comment)
      taken(
        await createMessage(
          channelId,
          comment,
          [],
          undefined,
          undefined,
          delivery.commentNonce,
        ),
      );
    return null;
  } catch (error) {
    return {
      ...delivery,
      forwarded,
      error: sendFailure(error, "bind", false).text,
    };
  } finally {
    if (stampHolds(stamp)) void refreshChatWorkflows(client, stamp, channelId);
  }
}
