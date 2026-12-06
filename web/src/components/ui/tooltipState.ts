// The decisions of a tooltip (Tooltip.tsx) that do not need a page: where
// it is drawn, what Esc does to it, and that only one shows at a time.

/**
 * Where a control's tooltip is drawn, as Popover.tsx places itself: in the
 * modal dialog the control sits in (outside it the page is inert and
 * below the top layer), else in the element in fullscreen that holds the
 * control (outside it nothing shows), else on the page.
 */
export function tooltipHost<E>(
  anchor: { closest(selector: "dialog"): E | null },
  fullscreen: (E & { contains(node: unknown): boolean }) | null,
  page: E,
): E {
  const dialog = anchor.closest("dialog");
  if (dialog) return dialog;
  return fullscreen?.contains(anchor) ? fullscreen : page;
}

/**
 * Esc while a tooltip shows: it goes in any case (true). Shown for the
 * keyboard focus, putting it away is all the press does, as in the server
 * rail; under a resting pointer the press goes on to what it does anyway,
 * such as "als gelesen markieren". In any modal dialog (`modal`) the
 * press goes on as well: Esc closes the dialog, and the tooltip goes with
 * it. The phone's navigation drawer, for one, shows a tooltip on every rail
 * control the focus reaches, and Esc closes it from there too (GEL-524).
 */
export function tooltipEscape(
  event: { key: string; defaultPrevented: boolean; preventDefault(): void },
  keyboard: boolean,
  modal: boolean,
): boolean {
  if (event.key !== "Escape") return false;
  if (keyboard && !modal && !event.defaultPrevented) event.preventDefault();
  return true;
}

/** Whether the element a key was pressed on sits in an open modal dialog,
 * which Esc closes (tooltipEscape). */
export function inModalDialog(target: EventTarget | null): boolean {
  return target instanceof Element && target.closest("dialog:modal") !== null;
}

// The tooltip on the page, by the function that puts it away.
let current: (() => void) | null = null;

/** About to show: the one up elsewhere goes at once, so moving from one
 * control to the next never shows two. */
export function claimTooltip(hide: () => void): void {
  if (current && current !== hide) current();
  current = hide;
}

/** Gone: nothing to put away any more. */
export function releaseTooltip(hide: () => void): void {
  if (current === hide) current = null;
}
