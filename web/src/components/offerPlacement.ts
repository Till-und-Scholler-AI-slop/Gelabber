// Where the offer to turn notifications on sits (NotificationOffer.tsx,
// AppShell.tsx; GEL-514, F22).
import { useMediaQuery } from "./useMediaQuery.ts";

/** The web's phone layout (ui.css), where the offer sits at the bottom. */
export const PHONE_LAYOUT = "(max-width: 800px), (pointer: coarse)";

/**
 * On a phone at the bottom, in thumb reach, with the toasts over the
 * composer (Toasts.tsx), clear of it and of the message pop-ups, which come
 * in at the top there. Wider, it stays in the notices under the top bar.
 */
export function useOfferAtBottom(): boolean {
  return useMediaQuery(PHONE_LAYOUT);
}
