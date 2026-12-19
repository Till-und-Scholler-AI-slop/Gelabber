// What "s/old/new" and "+👍" in the composer do to the conversation's messages
// (GEL-340). Each answers whether the draft is used up; where it is not, a
// notice says why and the draft stays.

import { useQueryClient } from "@tanstack/react-query";

import { takeStamp } from "../auth/scope.ts";
import { useBlockedIds } from "../blocks/queries.ts";
import { fieldMessage } from "../auth/rules.ts";
import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { replaceFirst } from "../messages/commands.ts";
import { recordEmojiUse } from "../messages/emojiUsage.ts";
import { emojiOfToday } from "../messages/mentions.ts";
import { addReaction, hasReacted } from "../messages/reactions.ts";
import { normaliseContent, validateContent } from "../messages/rules.ts";
import { reactionKey } from "../messages/serverEmoji.ts";
import { asGif, type Message } from "../messages/types.ts";
import { hasText } from "./editDrafts.ts";
import { useServerEmoji } from "./serverEmojiContext.ts";
import { notify } from "./toasts.ts";

export type TextCommands = {
  replace: (find: string, by: string) => boolean;
  react: (emoji: string) => boolean;
};

const unsent = (message: Message) => message.id.startsWith("tmp:");

function refuse(
  key: Extract<keyof typeof chat.de, `textCommand.${string}`>,
): false {
  notify(translate(chat, key));
  return false;
}

export function useTextCommands({
  edit,
  items,
  me,
  canReact,
  folds,
  onEdited,
  onReacted,
}: {
  edit: (id: string, content: string) => void;
  items: readonly Message[];
  me: string | undefined;
  canReact: boolean;
  /** The list folds the messages of blocked people. */
  folds: boolean;
  onEdited: (id: string) => void;
  onReacted: () => void;
}): TextCommands {
  const client = useQueryClient();
  const blocked = useBlockedIds();
  const serverEmoji = useServerEmoji();
  return {
    replace: (find, by) => {
      const message = items.findLast(
        (item) => item.author.id === me && hasText(item),
      );
      if (!message) return refuse("textCommand.noOwn");
      if (unsent(message)) return refuse("textCommand.unsent");
      const replaced = replaceFirst(
        emojiOfToday(message.content, serverEmoji),
        find,
        by,
      );
      if (replaced === null) return refuse("textCommand.noMatch");
      const content = normaliseContent(replaced);
      const bare = message.attachments.length === 0 && !asGif(message.gif);
      if (content === "" && bare) return refuse("textCommand.empty");
      const error = content === "" ? null : validateContent(content);
      if (error) {
        notify(fieldMessage("content", error));
        return false;
      }
      if (content !== message.content) edit(message.id, content);
      onEdited(message.id);
      return true;
    },
    react: (picked) => {
      if (!canReact) return refuse("textCommand.noReactions");
      const message = items.findLast(
        (item) => !folds || !blocked.has(item.author.id),
      );
      if (!message) return refuse("textCommand.noMessage");
      if (unsent(message)) return refuse("textCommand.unsent");
      const scope = takeStamp();
      if (!scope) return false;
      const emoji = reactionKey(message.reactions, picked);
      if (!hasReacted(client, message, emoji, scope.userId)) {
        addReaction(client, message, emoji, scope);
        recordEmojiUse(emoji, "reaction");
      }
      onReacted();
      return true;
    },
  };
}
