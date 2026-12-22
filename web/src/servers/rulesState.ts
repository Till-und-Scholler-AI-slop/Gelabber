// Which rules (GEL-160) are open, and which the user closed without
// accepting; kept while the app runs (Rules.tsx).

import { create } from "zustand";

type RulesState = {
  /** The server whose rules the user opened. */
  opened: string | null;
  /** What was closed without accepting: account, server, membership and
   * version. */
  closed: ReadonlySet<string>;
};

export const useRulesState = create<RulesState>()(() => ({
  opened: null,
  closed: new Set(),
}));

export const openRules = (serverId: string) =>
  useRulesState.setState({ opened: serverId });
