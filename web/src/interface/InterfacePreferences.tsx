import { useLayoutEffect } from "react";
import { useDrawnScale } from "./drawnScale.ts";
import {
  messageScaleFactor,
  scaleFactor,
  useInterfacePreferences,
} from "./preferences.ts";
import { useReducedMotion } from "./useReducedMotion.ts";

export function InterfacePreferences() {
  const compactRooms = useInterfacePreferences((s) => s.compactRooms);
  const messageScale = useInterfacePreferences((s) => s.messageScale);
  const reducedMotion = useReducedMotion();
  const drawn = useDrawnScale();
  // Before the first paint, so a larger text size never jumps in.
  useLayoutEffect(() => {
    const root = document.documentElement;
    root.dataset.compactRooms = String(compactRooms);
    root.dataset.reducedMotion = String(reducedMotion);
    root.style.setProperty("--lr-ui-scale", String(scaleFactor(drawn)));
    root.style.setProperty(
      "--lr-message-font-scale",
      String(messageScaleFactor(messageScale)),
    );
  }, [compactRooms, messageScale, reducedMotion, drawn]);
  return null;
}
