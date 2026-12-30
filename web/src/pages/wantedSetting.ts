// A setting opened by its address, such as `/settings/media#output`, or by a
// search: unfolded, in view, with the focus, and lit for a moment. The row or
// heading has its key as `data-setting` (components/SettingsRows.tsx).

import { useEffect, type RefObject } from "react";

/** What means the reader took over: the page no longer moves by itself. */
const TAKES_OVER = ["wheel", "touchmove", "pointerdown", "keydown"] as const;

/** `asked` is another value when the address already open is asked for
 * again. `page` tells one page in the scroller from the next. */
export function useWantedSetting(
  scroller: RefObject<HTMLElement | null>,
  { page, setting, asked }: { page: string; setting: string; asked?: number },
): void {
  useEffect(() => {
    const root = scroller.current;
    if (!root || !setting) return;
    const stop = new AbortController();
    const selector = `[data-setting="${CSS.escape(setting)}"]`;
    let found: HTMLElement | null = null;
    const show = () =>
      found?.scrollIntoView({
        // Centred, a tall one would lose its top.
        block:
          found.matches("summary, .setting-group__head") ||
          found.offsetHeight > root.clientHeight
            ? "start"
            : "center",
      });
    const look = () => {
      found = root.querySelector<HTMLElement>(selector);
      if (!found) return;
      waiting.disconnect();
      for (
        let fold = found.closest("details");
        fold;
        fold = fold.parentElement?.closest("details") ?? null
      )
        fold.open = true;
      show();
      if (found.tabIndex < 0) found.tabIndex = -1;
      found.focus({ preventScroll: true });
      light(found);
      // What loads above it would push it out of view.
      const content = root.firstElementChild;
      if (!content) return;
      const sizes = new ResizeObserver(show);
      sizes.observe(content);
      stop.signal.addEventListener("abort", () => sizes.disconnect());
      found.addEventListener("blur", () => stop.abort(), {
        signal: stop.signal,
      });
    };
    // Its part of the page may still load.
    const waiting = new MutationObserver(look);
    // After the page's own move to its top (UserSettingsPage).
    const frame = requestAnimationFrame(() => {
      waiting.observe(root, { childList: true, subtree: true });
      look();
      for (const event of TAKES_OVER)
        window.addEventListener(event, () => stop.abort(), {
          signal: stop.signal,
          passive: true,
        });
    });
    stop.signal.addEventListener("abort", () => waiting.disconnect());
    return () => {
      cancelAnimationFrame(frame);
      waiting.disconnect();
      stop.abort();
    };
  }, [scroller, page, setting, asked]);
}

function light(element: HTMLElement): void {
  element.classList.remove("is-asked");
  // Again from its start when it is asked for twice.
  void element.offsetWidth;
  element.classList.add("is-asked");
  element.addEventListener(
    "animationend",
    () => element.classList.remove("is-asked"),
    { once: true },
  );
}
