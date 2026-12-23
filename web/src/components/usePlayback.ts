import { useState, type FocusEvent, type PointerEvent } from "react";

/**
 * Whether an animated picture plays: as the person chose for it, else on its
 * own (`autoplay`), under the mouse or with the keyboard's focus on it.
 * `watch` goes on the element that counts for the last two; a tap is neither,
 * so that it reaches `toggle` with the picture still at rest.
 */
export function usePlayback(autoplay: boolean) {
  const [chosen, setChosen] = useState<boolean | null>(null);
  const [hovered, setHovered] = useState(false);
  const [focused, setFocused] = useState(false);
  const playing = chosen ?? (autoplay || hovered || focused);
  return {
    playing,
    toggle: () => setChosen(!playing),
    watch: {
      onPointerEnter: (event: PointerEvent) =>
        setHovered(event.pointerType !== "touch"),
      onPointerLeave: () => setHovered(false),
      onFocus: (event: FocusEvent) =>
        setFocused(event.target.matches(":focus-visible")),
      onBlur: () => setFocused(false),
    },
  };
}
