// A message sound the browser blocked (GEL-125): after a reload in the
// background, autoplay rules keep a page quiet until someone clicks or types
// in it. Instead of swallowing that, the page says so once per load; the next
// click or key unlocks the sound and takes the notice away.
import { translate } from "../i18n/catalog.ts";
import { notifications } from "../i18n/catalogs/notifications.ts";

/** The notice stays until a click or a key takes it away. */
export const SOUND_NOTICE_MS = 24 * 60 * 60 * 1000;

type Listening = Pick<EventTarget, "addEventListener" | "removeEventListener">;

/** What `offer` uses: `unlock` plays from the gesture, `say` shows the
 * notice and returns its id, `dismiss` takes it away. `quiet` holds the
 * notice back while something else on screen asks for a click anyway (the
 * offer to turn notifications on, GEL-201): that click unlocks too. */
export type SoundUnlockDeps = {
  unlock: () => void;
  say: (text: string) => number | null;
  dismiss: (id: number) => void;
  target: Listening | null;
  quiet?: () => boolean;
};

/** Returns `offer`: call it when a sound was blocked. Only its first call
 * shows the notice; the first click or key after it unlocks. */
export function soundUnlockOffer(deps: SoundUnlockDeps): () => void {
  let offered = false;
  return () => {
    if (offered || !deps.target) return;
    offered = true;
    const target = deps.target;
    const id = deps.quiet?.()
      ? null
      : deps.say(translate(notifications, "alerts.soundBlocked"));
    const gesture = () => {
      target.removeEventListener("pointerdown", gesture, true);
      target.removeEventListener("keydown", gesture, true);
      deps.unlock();
      if (id !== null) deps.dismiss(id);
    };
    target.addEventListener("pointerdown", gesture, true);
    target.addEventListener("keydown", gesture, true);
  };
}
