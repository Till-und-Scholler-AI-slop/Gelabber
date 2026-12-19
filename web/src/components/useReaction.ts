import { useState } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";

import { stampHolds, takeStamp, type ScopeStamp } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { useReducedMotion } from "../interface/useReducedMotion.ts";
import { recordEmojiUse } from "../messages/emojiUsage.ts";
import {
  reactionMutationOptions,
  removalMutationOptions,
} from "../messages/reactions.ts";
import { reactionKey } from "../messages/serverEmoji.ts";
import type { Message } from "../messages/types.ts";

/** The viewer's reaction to one message, shared by its chips, the toolbar
 *  and the action sheet, so each shows the same pending vote. */
export function useReaction(message: Message, canReact: boolean) {
  const client = useQueryClient();
  const userId = useSession((state) => state.user?.id ?? "");
  const mutation = useMutation(
    reactionMutationOptions(client, message.channel_id, message.id),
  );
  const removing = useMutation(
    removalMutationOptions(client, message.channel_id, message.id),
  );
  // A request of this session still open.
  const pending = <T extends { scope: ScopeStamp }>(state: {
    isPending: boolean;
    variables?: T;
  }) =>
    state.isPending && state.variables && stampHolds(state.variables.scope)
      ? state.variables
      : undefined;
  const intent = pending(mutation);
  const removal = pending(removing);
  const busy = Boolean(intent || removal);
  // The chip of a reaction the viewer just added pops once (ReactionBar).
  const reduced = useReducedMotion();
  const [popped, setPopped] = useState<string | null>(null);
  const react = (picked: string, add: boolean) => {
    const emoji = reactionKey(message.reactions, picked);
    const scope = takeStamp();
    if (!scope || scope.userId !== userId || busy || (add && !canReact)) return;
    mutation.mutate({ emoji, add, scope });
    // Counted for the picker's "Frequently used", as in `useTextCommands`;
    // one taken back is not a use.
    if (add) recordEmojiUse(emoji, "reaction");
    setPopped(add && !reduced ? emoji : null);
    return scope;
  };
  /** A moderator takes `emoji` off: `of` one person's, or `null` for
   *  everyone's (GEL-149). */
  const remove = (emoji: string, of: string | null) => {
    const scope = takeStamp();
    if (!scope || scope.userId !== userId || busy) return;
    removing.mutate({ emoji, of, scope });
  };
  /** Adds `emoji`, or takes the viewer's own one back. */
  const toggle = (emoji: string) =>
    react(
      emoji,
      !(
        message.reactions
          .find(
            (reaction) =>
              reaction.emoji === reactionKey(message.reactions, emoji),
          )
          ?.user_ids.includes(userId) ?? false
      ),
    );
  // The picker is the row's, so the action sheet can open it too.
  const [picking, setPicking] = useState(false);
  const popDone = () => setPopped(null);
  return {
    userId,
    intent,
    removal,
    busy,
    react,
    remove,
    toggle,
    picking,
    setPicking,
    popped,
    popDone,
  };
}

export type Reacting = ReturnType<typeof useReaction>;
