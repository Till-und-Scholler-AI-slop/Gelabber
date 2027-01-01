// Contexts and handles MessagePane shares with its rows and composer.

import { createContext } from "react";
import type { NameMenuOf } from "./ConversationName.tsx";
import type { AvatarFrameFields } from "../auth/types.ts";
import type { Mark } from "../bookmarks/api.ts";
import { type SendAttempt } from "../messages/pending.ts";
import type { Message } from "../messages/types.ts";
import type { NameStyle } from "../people/nameStyle.ts";

// Shows an answered message: in the list when it is loaded, else in its
// context from the server.
export const JumpTo = createContext<(id: string) => void>(() => {});

/** How each author's name is drawn (`nameStyle`, GEL-321, GEL-82), by
 * user id: a server channel's from its members, a DM's or a group's from
 * its people. Someone missing is drawn plain. */
export const AuthorStyles = createContext<ReadonlyMap<string, NameStyle>>(
  new Map(),
);

/** Each author's avatar frame (`avatarFrames`, GEL-335) by user id, from
 * the same people. Someone missing has none, such as an author who left. */
export const AuthorFrames = createContext<
  ReadonlyMap<string, AvatarFrameFields>
>(new Map());

/** Rows of a server channel, whose messages can be flagged to the
 * server's moderators (GEL-136); a DM has none. */
export const FlagsToModerators = createContext(false);

/** The address of the pane's conversation (`appLinks.conversationPath`),
 * which a message's copied link is built on; none outside a pane. */
export const ConversationPath = createContext<string | null>(null);

/** Whether the server counts what the user has not read here: not in a post
 * they do not follow (GEL-272). */
export const CountsUnread = createContext(true);

/** The message whose files stand above the list (GEL-276): its row only says
 * how many they are. */
export const FilesAbove = createContext<string | null>(null);

/** The pins of the conversation (GEL-116) and how to change one; none where
 * the user may not, or until they are known. */
export const Pinning = createContext<{
  pinned: ReadonlySet<string>;
  set: (message: Message, on: boolean) => void;
} | null>(null);

/** The account's saved messages (GEL-120) by id, and how to change them; none
 * until they are known. */
export const Bookmarking = createContext<{
  marks: ReadonlyMap<string, Mark>;
  save: (messageId: string) => void;
  remove: (messageId: string) => void;
  /** Asks when to remind of the message. */
  remind: (messageId: string) => void;
} | null>(null);

/** Bans the author of a message who is no member of the server any more
 * (GEL-121): the moderator's, in a server channel; none elsewhere. */
export const BanAuthor = createContext<
  ((author: { id: string; name: string }) => void) | null
>(null);

/** What a profile shows at once of someone who is no member (GEL-313). */
export type KnownPerson = { name: string; avatar_url: string | null };

/** Opens the profile card of someone of the conversation (GEL-100); none
 * outside a pane. `known` stands in for someone the page has no card of,
 * such as a message's author who left the server. */
export const OpenProfile = createContext<
  ((userId: string, known?: KnownPerson) => void) | null
>(null);

/** What a row that is not sent yet offers besides "Verwerfen". */
export type AttemptActions = {
  retry: (attempt: SendAttempt) => void;
  /** Back into the composer, to change it before sending again. */
  edit: (attempt: SendAttempt) => void;
  /** Stops its upload, and back into the composer. */
  cancel: (attempt: SendAttempt) => void;
  canSendFiles: boolean;
};
export const AttemptActionsContext = createContext<AttemptActions | null>(null);

export type ComposerHandle = { takeBack: (attempt: SendAttempt) => void };

/** The menu a conversation's name opens; none outside a pane's header. */
export const NameMenu = createContext<NameMenuOf | null>(null);
