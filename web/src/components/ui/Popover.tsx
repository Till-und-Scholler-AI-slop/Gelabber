import {
  useCallback,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
import { createPortal } from "react-dom";

import { pageZoom } from "../../interface/zoom.ts";
import { dialogInitialFocus } from "../dialogFocus.ts";
import { backdropClicks, focusLeftWith, outsideBox } from "../modalClose.ts";
import { useMediaQuery } from "../useMediaQuery.ts";
import {
  POPOVER_SHEET_QUERY,
  popoverOrigin,
  popoverPosition,
  type PopoverPlacement,
} from "./popoverPosition.ts";
import type { PresenceState } from "./presence.ts";
import { useLastOpen, usePresence } from "./usePresence.ts";
import { useSheetDrag } from "./useSheetDrag.ts";
import "./ui.css";

export type { PopoverPlacement };

const FOCUSABLE =
  'a[href], button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"])';

function focusInside(container: HTMLElement) {
  const target =
    container.querySelector<HTMLElement>("[autofocus]") ??
    container.querySelector<HTMLElement>(FOCUSABLE) ??
    container;
  target.focus({ preventScroll: true });
}

type PopoverProps = {
  open: boolean;
  onClose: () => void;
  /** The control that opens it: the popover sits next to it, and focus goes back to it. */
  anchor: RefObject<HTMLElement | null>;
  /** Names the popover; the bottom sheet also shows it as its title. */
  label: string;
  placement?: PopoverPlacement;
  /** `menu` when the children are `menuitem` entries. */
  role?: "dialog" | "menu";
  children: ReactNode;
  className?: string;
  /** False for a line to read, which stays at its anchor on a phone too. */
  sheet?: boolean;
  /** As wide as the anchor at least, like a select's list. */
  matchAnchorWidth?: boolean;
  /** Esc inside: true when the content took it (a submenu closed), so the
   * popover stays open. */
  onEscape?: () => boolean;
};

type SurfaceProps = PopoverProps & {
  /** Takes the panel or sheet, for its exit. */
  onSurface: (element: HTMLElement | null) => void;
  state: PresenceState;
};

/**
 * A small panel attached to the control that opened it. Esc, a press
 * outside and tabbing away close it; focus starts inside and returns to the
 * opener. Under 640px or on a touch screen it is a bottom sheet, unless
 * `sheet` is false, which also closes when it is dragged down by its handle
 * or title. Closed, it stays a moment for its exit, inert and showing what
 * it showed.
 */
export function Popover(props: PopoverProps) {
  const narrow = useMediaQuery(POPOVER_SHEET_QUERY);
  const surface = useRef<HTMLElement>(null);
  const onSurface = useCallback((element: HTMLElement | null) => {
    surface.current = element;
  }, []);
  const { mounted, state } = usePresence(props.open, surface);
  const [label, children] = useLastOpen(props.open, [
    props.label,
    props.children,
  ] as const);
  if (!mounted) return null;
  const Surface =
    narrow && props.sheet !== false ? PopoverSheet : AnchoredPopover;
  return (
    <Surface {...props} label={label} onSurface={onSurface} state={state}>
      {children}
    </Surface>
  );
}

function useLatest<T>(value: T) {
  const ref = useRef(value);
  useLayoutEffect(() => {
    ref.current = value;
  });
  return ref;
}

/** Back to the opener when focus was in the panel, or was lost with it. */
function returnFocus(panel: HTMLElement | null, anchor: HTMLElement | null) {
  if (anchor?.isConnected && focusLeftWith(panel, document.activeElement))
    anchor.focus({ preventScroll: true });
}

function AnchoredPopover({
  onClose,
  anchor,
  label,
  placement = "bottom-start",
  role = "dialog",
  children,
  className,
  matchAnchorWidth = false,
  onEscape,
  onSurface,
  state,
}: SurfaceProps) {
  const panel = useRef<HTMLDivElement>(null);
  const escape = useLatest(onEscape);
  const attach = useCallback(
    (element: HTMLDivElement | null) => {
      panel.current = element;
      onSurface(element);
    },
    [onSurface],
  );
  const open = state === "open";
  const close = useLatest(onClose);
  // Rendered into the dialog it is used in, if any: outside a modal dialog
  // the page is inert. The same for an element in fullscreen, outside which
  // nothing shows. A marker where the popover is placed finds it.
  const [host, setHost] = useState<Element | null>(null);
  const marker = useCallback((element: HTMLElement | null) => {
    if (!element) return;
    const fullscreen = document.fullscreenElement;
    setHost(
      element.closest("dialog") ??
        (fullscreen?.contains(element) ? fullscreen : document.body),
    );
  }, []);

  // Placed, focused and listening while open; once closed it lets go at
  // once (focus back to the opener) and only plays its exit.
  useLayoutEffect(() => {
    const element = panel.current;
    const opener = anchor.current;
    if (!open || !element || !opener) return;
    const place = () => {
      const box = opener.getBoundingClientRect();
      const zoom = pageZoom(element);
      if (matchAnchorWidth) element.style.minWidth = `${box.width / zoom}px`;
      const size = { width: element.offsetWidth, height: element.offsetHeight };
      const position = popoverPosition(
        box,
        size,
        { width: window.innerWidth, height: window.innerHeight },
        placement,
        zoom,
      );
      element.style.top = `${position.top}px`;
      element.style.left = `${position.left}px`;
      element.style.transformOrigin = popoverOrigin(box, position, size, zoom);
    };
    place();
    focusInside(element);
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target as Node;
      if (!element.contains(target) && !opener.contains(target))
        close.current();
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      // A dialog opened from the panel, such as the status's emoji picker,
      // closes on its own Esc and leaves the panel open.
      const dialog = (event.target as Element).closest?.("dialog");
      if (dialog && element.contains(dialog)) return;
      // Handled here: an enclosing dialog must not close on the same Esc.
      event.preventDefault();
      event.stopPropagation();
      if (escape.current?.()) return;
      opener.focus({ preventScroll: true });
      close.current();
    };
    const onFocusOut = (event: FocusEvent) => {
      const next = event.relatedTarget as Node | null;
      if (next && !element.contains(next) && !opener.contains(next))
        close.current();
    };
    const resize = new ResizeObserver(place);
    resize.observe(element);
    window.addEventListener("resize", place);
    window.addEventListener("scroll", place, true);
    document.addEventListener("pointerdown", onPointerDown, true);
    document.addEventListener("keydown", onKeyDown, true);
    element.addEventListener("focusout", onFocusOut);
    return () => {
      resize.disconnect();
      window.removeEventListener("resize", place);
      window.removeEventListener("scroll", place, true);
      document.removeEventListener("pointerdown", onPointerDown, true);
      document.removeEventListener("keydown", onKeyDown, true);
      element.removeEventListener("focusout", onFocusOut);
      returnFocus(element, opener);
    };
  }, [open, anchor, close, escape, placement, matchAnchorWidth, host]);

  return (
    <>
      <span ref={marker} hidden />
      {host
        ? createPortal(
            <div
              ref={attach}
              role={role}
              aria-label={label}
              tabIndex={-1}
              data-state={state}
              inert={!open}
              className={["ui-popover", className].filter(Boolean).join(" ")}
            >
              {children}
            </div>,
            host,
          )
        : null}
    </>
  );
}

function PopoverSheet({
  onClose,
  anchor,
  label,
  role = "dialog",
  children,
  className,
  onSurface,
  state,
}: SurfaceProps) {
  const dialog = useRef<HTMLDialogElement>(null);
  const attach = useCallback(
    (element: HTMLDialogElement | null) => {
      dialog.current = element;
      onSurface(element);
    },
    [onSurface],
  );
  const open = state === "open";
  const drag = useSheetDrag(dialog, open, onClose);
  const [backdrop] = useState(backdropClicks);
  // Closed (or gone while open), it lets go of the page and focus at once,
  // so an entry that moves focus, like "Antworten" to the composer, keeps
  // it; ui.css keeps the sheet drawn while it slides away.
  useLayoutEffect(() => {
    const element = dialog.current;
    const opener = anchor.current;
    if (!element || !open) return;
    if (!element.open) element.showModal();
    return () => {
      if (element.open) element.close();
      returnFocus(element, opener);
    };
  }, [open, anchor]);
  return createPortal(
    <dialog
      ref={attach}
      aria-label={label}
      data-state={state}
      inert={!open}
      className={["ui-sheet", className].filter(Boolean).join(" ")}
      onCancel={(event) => {
        event.preventDefault();
        if (open) onClose();
      }}
      onPointerDown={backdrop.press}
      onClick={(event) => {
        if (
          backdrop.onDialog(event) &&
          open &&
          outsideBox(event, event.currentTarget.getBoundingClientRect())
        )
          onClose();
      }}
    >
      <div className="ui-sheet__grip" aria-hidden="true" {...drag} />
      {/* Focus starts on the title, not on the first entry: on a phone that
          would open the keyboard for a text field or suggest a choice
          nobody made. */}
      <h2
        className="ui-sheet__title"
        tabIndex={-1}
        {...dialogInitialFocus(true)}
        {...drag}
      >
        {label}
      </h2>
      <div
        role={role === "menu" ? "menu" : undefined}
        aria-label={role === "menu" ? label : undefined}
      >
        {children}
      </div>
    </dialog>,
    document.body,
  );
}
