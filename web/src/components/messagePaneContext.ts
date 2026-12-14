// Contexts and handles MessagePane shares with its rows and composer.

import { createContext } from "react";
import { type SendAttempt } from "../messages/pending.ts";
import type { RoleColor } from "../servers/types.ts";

// Shows an answered message: in the list when it is loaded, else in its
// context from the server.
export const JumpTo = createContext<(id: string) => void>(() => {});

/** The colour of each author's highest role, by user id, for their name
 * (GEL-321). A server channel's; a DM has none. */
export const AuthorColors = createContext<ReadonlyMap<string, RoleColor>>(
  new Map(),
);

/** The address of the pane's conversation (`appLinks.conversationPath`),
 * which a message's copied link is built on; none outside a pane. */
export const ConversationPath = createContext<string | null>(null);

/** What a row that was not sent offers besides "Verwerfen". */
export type AttemptActions = {
  retry: (attempt: SendAttempt) => void;
  /** Back into the composer, to change it before sending again. */
  edit: (attempt: SendAttempt) => void;
  canSendFiles: boolean;
};
export const AttemptActionsContext = createContext<AttemptActions | null>(null);

export type ComposerHandle = { takeBack: (attempt: SendAttempt) => void };
