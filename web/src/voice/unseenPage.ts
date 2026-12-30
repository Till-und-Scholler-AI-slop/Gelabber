// GEL-1033: while nobody can see a call's cameras, they need not arrive.
import { usePopout } from "./popout.ts";

/** A short look at another tab or window changes nothing. */
export const UNSEEN_AFTER_MS = 10_000;

/** The page is hidden, and no picture of it is in a window of its own. */
const hidden = (): boolean =>
  document.visibilityState === "hidden" &&
  usePopout.getState().open === null &&
  !document.pictureInPictureElement;

/** Tells `change` that the page has been out of sight for `UNSEEN_AFTER_MS`,
 * and at once when it is back. Returns what stops it. */
export function followUnseenPage(
  change: (unseen: boolean) => void,
): () => void {
  if (typeof document === "undefined") return () => {};
  let unseen = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const look = () => {
    if (hidden()) {
      timer ??= setTimeout(() => {
        unseen = true;
        change(true);
      }, UNSEEN_AFTER_MS);
      return;
    }
    clearTimeout(timer);
    timer = undefined;
    if (!unseen) return;
    unseen = false;
    change(false);
  };
  const events = [
    "visibilitychange",
    "enterpictureinpicture",
    "leavepictureinpicture",
  ];
  for (const event of events) document.addEventListener(event, look);
  const unsubscribe = usePopout.subscribe(look);
  look();
  return () => {
    clearTimeout(timer);
    for (const event of events) document.removeEventListener(event, look);
    unsubscribe();
  };
}
