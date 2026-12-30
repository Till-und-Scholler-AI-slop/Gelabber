import { useRef, useState } from "react";
import {
  useMutation,
  useMutationState,
  useQueryClient,
} from "@tanstack/react-query";

import { stampHolds, takeStamp } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { useReducedMotion } from "../interface/useReducedMotion.ts";
import { recordEmojiUse } from "../messages/emojiUsage.ts";
import {
  displayedReactions,
  reactionMutationOptions,
  removalMutationOptions,
  voteOf,
  votesOnTheWay,
} from "../messages/reactions.ts";
import {
  emojiInWords,
  emojiToken,
  parseEmojiToken,
  reactionKey,
} from "../messages/serverEmoji.ts";
import type { Message, Reaction } from "../messages/types.ts";
import { useServerEmoji } from "./serverEmojiContext.ts";

/** A reaction as the row shows it. */
export type ShownReaction = Reaction & {
  /** The emoji in words: a server's own is `:name:`. */
  name: string;
  /** The picture of a server's own emoji. */
  picture?: string;
  /** What the picker calls it: a server's own emoji under today's name. */
  token: string;
  mine: boolean;
};

/** The viewer's reactions to one message, shared by its chips, the toolbar,
 *  the action sheet, the picker and "View reactions", so each shows the same
 *  pending votes. */
export function useReaction(message: Message, canReact: boolean) {
  const client = useQueryClient();
  const userId = useSession((state) => state.user?.id ?? "");
  const serverEmoji = useServerEmoji();
  const mutation = useMutation(
    reactionMutationOptions(client, message.channel_id, message.id),
  );
  const removing = useMutation(
    removalMutationOptions(client, message.channel_id, message.id),
  );
  // Several at once, while the picker stays open (GEL-100).
  const votes = useMutationState({
    filters: votesOnTheWay(message.id),
    select: ({ state }) => voteOf(state),
  }).filter((vote) => vote !== undefined);
  const removal =
    removing.isPending && stampHolds(removing.variables.scope)
      ? removing.variables
      : undefined;
  // A reaction with an emoji the server no longer has goes with it.
  const reactions = displayedReactions(
    message.reactions,
    userId,
    votes,
    removal,
  ).flatMap((reaction): ShownReaction[] => {
    const id = parseEmojiToken(reaction.emoji)?.id;
    const own = id ? serverEmoji.find((emoji) => emoji.id === id) : undefined;
    if (id && !own) return [];
    return [
      {
        ...reaction,
        name: emojiInWords(reaction.emoji, serverEmoji),
        picture: own?.url,
        token: own ? emojiToken(own) : reaction.emoji,
        mine: reaction.user_ids.includes(userId),
      },
    ];
  });
  /** Whether a change to `emoji` is on its way: another waits for it. */
  const busy = (emoji: string) =>
    removal !== undefined ||
    votes.some((vote) => vote.emoji === reactionKey(message.reactions, emoji));
  // The chip of a reaction the viewer just added pops once (ReactionBar).
  const reduced = useReducedMotion();
  const [popped, setPopped] = useState<string | null>(null);
  const react = (picked: string, add: boolean) => {
    const emoji = reactionKey(message.reactions, picked);
    const scope = takeStamp();
    if (!scope || scope.userId !== userId || busy(emoji) || (add && !canReact))
      return;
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
    if (!scope || scope.userId !== userId || busy(emoji)) return;
    removing.mutate({ emoji, of, scope });
  };
  /** Adds `emoji`, or takes the viewer's own one back. */
  const toggle = (emoji: string) => {
    const key = reactionKey(message.reactions, emoji);
    return react(
      emoji,
      !reactions.some((reaction) => reaction.emoji === key && reaction.mine),
    );
  };
  // The picker is the row's, so the action sheet can open it too.
  // First the usual ones in a row, then all of them.
  const [picking, setShownPicker] = useState<"row" | "all" | null>(null);
  // Opened by a key on the message, the picker hands the focus back to it.
  const pickedFrom = useRef<Element | null>(null);
  const setPicking = (next: "row" | "all" | null) => {
    if (picking === null) pickedFrom.current = document.activeElement;
    setShownPicker(next);
  };
  /** Once the picker closed and gave the focus to `button`, or lost it with
   * that. */
  const returnFocus = (button: HTMLElement | null) => {
    const from = pickedFrom.current;
    pickedFrom.current = null;
    const now = document.activeElement;
    if (
      from instanceof HTMLElement &&
      from !== document.body &&
      from.isConnected &&
      (now === button || now === document.body)
    )
      from.focus({ preventScroll: true });
  };
  // So is "View reactions" (GEL-100): the emoji it shows the people of.
  const [viewing, setViewing] = useState<string | null>(null);
  if (viewing !== null && reactions.length === 0) setViewing(null);
  const popDone = () => setPopped(null);
  return {
    userId,
    reactions,
    busy,
    react,
    remove,
    toggle,
    picking,
    setPicking,
    returnFocus,
    viewing,
    setViewing,
    popped,
    popDone,
  };
}

export type Reacting = ReturnType<typeof useReaction>;
