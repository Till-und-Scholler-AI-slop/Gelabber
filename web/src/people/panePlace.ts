// Where a message pane's people are (GEL-313): what their menu offers
// there. Given by the page around the pane; none elsewhere.

import { createContext } from "react";

import type { ServerDetail } from "../servers/types.ts";

export type PanePlace = {
  surface: "server-channel" | "dm";
  /** The channel's server, for its moderation; none in a DM. */
  server: ServerDetail | null;
  /** The channel, when the viewer may write in it: "Erwähnen". */
  mentionIn: string | null;
};

export const PanePersonPlace = createContext<PanePlace | null>(null);
