import { useLayoutEffect } from "react";
import { useDrawnScale } from "./drawnScale.ts";
import { scaleFactor, useInterfacePreferences } from "./preferences.ts";

export function InterfacePreferences() {
  const compactRooms = useInterfacePreferences((s) => s.compactRooms);
  const reducedMotion = useInterfacePreferences((s) => s.reducedMotion);
  const drawn = useDrawnScale();
  // Before the first paint, so a larger text size never jumps in.
  useLayoutEffect(() => {
    const root = document.documentElement;
    root.dataset.compactRooms = String(compactRooms);
    root.dataset.reducedMotion = String(reducedMotion);
    root.style.setProperty("--lr-ui-scale", String(scaleFactor(drawn)));
  }, [compactRooms, reducedMotion, drawn]);
  return null;
}
