// A settings section opened by its address, such as
// `/settings/audio#output` (settingsAreas.ts SETTINGS_SECTIONS): in view,
// with the focus on its heading.

import {
  createContext,
  useContext,
  useEffect,
  useRef,
  type RefObject,
} from "react";

import type { SettingsSection } from "./settingsAreas.ts";

/** The section the address names, from UserSettingsPage. `asked` is another
 * value when the address already open is asked for again. */
export const WantedSection = createContext<{
  section: string;
  asked?: number;
}>({ section: "" });

/** What means the reader took over: the page no longer moves by itself. */
const TAKES_OVER = ["wheel", "touchmove", "pointerdown", "keydown"] as const;

/** What the section's heading takes, to spread on it. `reveal` runs before
 * the move there, to unfold what holds it. */
export function useSettingsSection<T extends HTMLElement>(
  id: SettingsSection,
  reveal?: (heading: T) => void,
): {
  id: string;
  ref: RefObject<T | null>;
  tabIndex: -1;
  "data-settings-section": true;
} {
  const ref = useRef<T>(null);
  const unfold = useRef(reveal);
  const { section, asked } = useContext(WantedSection);
  const wanted = section === id;

  useEffect(() => {
    if (!wanted) return;
    const stop = new AbortController();
    // After the page's own move to its top and its heading
    // (UserSettingsPage).
    const frame = requestAnimationFrame(() => {
      const heading = ref.current;
      if (!heading) return;
      unfold.current?.(heading);
      const show = () => heading.scrollIntoView({ block: "start" });
      show();
      heading.focus({ preventScroll: true });
      // What loads above it would push it out of view.
      const area = heading.closest(".settings-area");
      if (!area) return;
      const sizes = new ResizeObserver(show);
      sizes.observe(area);
      stop.signal.addEventListener("abort", () => sizes.disconnect());
      for (const event of TAKES_OVER)
        window.addEventListener(event, () => stop.abort(), {
          signal: stop.signal,
          passive: true,
        });
      heading.addEventListener("blur", () => stop.abort(), {
        signal: stop.signal,
      });
    });
    return () => {
      cancelAnimationFrame(frame);
      stop.abort();
    };
  }, [wanted, asked]);

  return { id, ref, tabIndex: -1, "data-settings-section": true };
}
