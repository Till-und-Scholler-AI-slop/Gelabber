// "Als ungelesen markieren" holds the open conversation unread (GEL-225):
// it does not mark itself read again until the reader leaves it and comes
// back, leaves its end and stays at the end again for a moment, or marks it
// read on purpose. The same rule holds in the desktop app.
import { create } from "zustand";

/** How long the view stays at the end again before the hold ends. */
export const SETTLE_MS = 2_000;

/** Where the view of a held conversation is since the hold began: `kept`
 * at its end, `away` it left the end, `settling` back at the end after
 * leaving, until `SETTLE_MS` end the hold. */
type Phase = "kept" | "away" | "settling";

const useHolds = create<Readonly<Record<string, Phase>>>(() => ({}));
const settling = new Map<string, ReturnType<typeof setTimeout>>();

function enter(channelId: string, phase: Phase): void {
  clearTimeout(settling.get(channelId));
  settling.delete(channelId);
  if (phase === "settling")
    settling.set(
      channelId,
      setTimeout(() => releaseUnreadHold(channelId), SETTLE_MS),
    );
  useHolds.setState({ [channelId]: phase });
}

/** Set before the request: the pane must not read it in the meantime. */
export function holdUnread(channelId: string): void {
  enter(channelId, "kept");
}

export function releaseUnreadHold(channelId: string): void {
  clearTimeout(settling.get(channelId));
  settling.delete(channelId);
  if (!(channelId in useHolds.getState())) return;
  useHolds.setState((holds) => {
    const rest = { ...holds };
    delete rest[channelId];
    return rest;
  }, true);
}

/** Where the pane's view of `channelId` is now. A view that was not at the
 * end when the hold began counts as having left it. */
export function viewAtEnd(channelId: string, atEnd: boolean): void {
  const phase = useHolds.getState()[channelId];
  if (!phase) return;
  const next: Phase = !atEnd ? "away" : phase === "kept" ? "kept" : "settling";
  if (next !== phase) enter(channelId, next);
}

export function useUnreadHeld(channelId: string): boolean {
  return useHolds((holds) => channelId in holds);
}

export function isUnreadHeld(channelId: string): boolean {
  return channelId in useHolds.getState();
}
