// Which control a modal `<dialog>` focuses when it opens.
//
// `showModal()` focuses the first descendant carrying the `autofocus`
// attribute. On the client React's `autoFocus` prop does not set that
// attribute; it only calls `focus()` at mount, which is a no-op while the
// dialog is still closed. So the attribute is set by hand, and `autoFocus`
// stays for the markup (server render, tests) and for a control that mounts
// inside an already open dialog.

function markAutofocus(element: HTMLElement | null) {
  element?.setAttribute("autofocus", "");
}

export function dialogInitialFocus(on: boolean | undefined) {
  return on ? { autoFocus: true, ref: markAutofocus } : {};
}

function clearAutofocus(element: HTMLElement | null) {
  element?.removeAttribute("autofocus");
}

/** As `dialogInitialFocus`, for a control whose turn can pass to another
 * while it stays mounted (a popover opened again before it went): the
 * attribute also goes when `on` does. */
export function dialogFocusWhen(on: boolean) {
  return { autoFocus: on, ref: on ? markAutofocus : clearAutofocus };
}
