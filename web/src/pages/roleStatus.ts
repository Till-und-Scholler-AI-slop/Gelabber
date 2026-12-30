// How a change in the role editor went, with a way back for a while.

import type {
  InlineStatusValue,
  useInlineStatus,
} from "../components/ui/useInlineStatus.ts";

export type Status = ReturnType<typeof useInlineStatus>;

/** How long "Gespeichert." offers "Rückgängig" after a switch or colour. */
const UNDO_MS = 10_000;

/** The success line, with its undo button for `UNDO_MS` when given one. */
export function savedLine(
  message: string,
  undo?: { label: string; onClick: () => void },
): InlineStatusValue {
  return undo
    ? { tone: "success", message, action: undo, ms: UNDO_MS }
    : { tone: "success", message };
}
