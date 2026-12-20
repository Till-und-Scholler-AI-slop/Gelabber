import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type FocusEvent,
  type PointerEvent,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";

import { pageZoom } from "../../interface/zoom.ts";
import { TIP_GRACE_MS, TIP_WARM_MS, tipDelay } from "../tooltipTiming.ts";
import {
  claimTooltip,
  inModalDialog,
  releaseTooltip,
  tooltipEscape,
  tooltipHost,
} from "./tooltipState.ts";
import "./ui.css";

/** What the control spreads onto itself so its tooltip follows it. */
export type TooltipTrigger = {
  onPointerEnter: (event: PointerEvent<HTMLElement>) => void;
  onPointerLeave: () => void;
  onFocus: (event: FocusEvent<HTMLElement>) => void;
  onBlur: () => void;
};

// Once one is up, the next shows at once (tooltipTiming.ts); the one
// before goes as it does (claimTooltip).
let showing = 0;
let warmUntil = 0;

/** Where a tooltip shows: at `anchor`, drawn in `host`. */
export type TipPlace = {
  anchor: HTMLElement;
  host: Element;
  /** Keyboard focus asked for it. */
  keyboard: boolean;
};

/** Where a tooltip shows now, and what its control spreads onto itself. The
 * caller draws `Tip` at `at` while it has something to say. */
export function useTip(): {
  trigger: TooltipTrigger;
  at: TipPlace | null;
  hide: () => void;
} {
  const [shown, setShown] = useState<TipPlace | null>(null);
  const timer = useRef<number | undefined>(undefined);

  const hideNow = useCallback(() => {
    window.clearTimeout(timer.current);
    setShown(null);
  }, []);

  useEffect(
    () => () => {
      window.clearTimeout(timer.current);
      releaseTooltip(hideNow);
    },
    [hideNow],
  );

  const show = (anchor: HTMLElement, keyboard: boolean) => {
    window.clearTimeout(timer.current);
    const host = tooltipHost<Element>(
      anchor,
      document.fullscreenElement,
      document.body,
    );
    const delay = tipDelay({
      showing: showing > 0,
      warm: Date.now() < warmUntil,
      keyboard,
    });
    const next = { anchor, host, keyboard };
    const appear = () => {
      claimTooltip(hideNow);
      setShown(next);
    };
    if (delay === 0) appear();
    else timer.current = window.setTimeout(appear, delay);
  };
  const hide = (at: "once" | "soon") => {
    window.clearTimeout(timer.current);
    if (at === "once") hideNow();
    else timer.current = window.setTimeout(hideNow, TIP_GRACE_MS);
  };

  return {
    trigger: {
      onPointerEnter: (event) => {
        if (event.pointerType === "mouse") show(event.currentTarget, false);
      },
      onPointerLeave: () => hide("soon"),
      onFocus: (event) => {
        if (event.currentTarget.matches(":focus-visible"))
          show(event.currentTarget, true);
      },
      onBlur: () => hide("once"),
    },
    at: shown,
    hide: hideNow,
  };
}

/** A tooltip on the page, at the control `useTip` says. */
export function Tip({
  at,
  hide,
  className = "",
  children,
}: {
  at: TipPlace;
  hide: () => void;
  className?: string;
  children: ReactNode;
}) {
  const tip = useRef<HTMLDivElement>(null);
  const { anchor, host, keyboard } = at;

  useEffect(() => {
    showing += 1;
    const onKeyDown = (event: KeyboardEvent) => {
      if (tooltipEscape(event, keyboard, inModalDialog(event.target))) hide();
    };
    document.addEventListener("keydown", onKeyDown);
    return () => {
      showing -= 1;
      warmUntil = Date.now() + TIP_WARM_MS;
      releaseTooltip(hide);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [keyboard, hide]);

  // Above the control, centred, kept inside the window; below it where
  // there is no room above.
  useLayoutEffect(() => {
    const element = tip.current;
    if (!element) return;
    const zoom = pageZoom(anchor);
    const box = anchor.getBoundingClientRect();
    const width = element.offsetWidth;
    const height = element.offsetHeight;
    const viewport = window.innerWidth / zoom;
    const middle = (box.left + box.right) / 2 / zoom;
    const left = Math.min(
      Math.max(8, middle - width / 2),
      Math.max(8, viewport - 8 - width),
    );
    const above = box.top / zoom - 6 - height;
    element.style.left = `${left}px`;
    element.style.top = `${above >= 8 ? above : box.bottom / zoom + 6}px`;
  });

  return createPortal(
    <div
      ref={tip}
      className={`ui-tooltip${className ? ` ${className}` : ""}`}
      aria-hidden="true"
    >
      {children}
    </div>,
    host,
  );
}

/**
 * The tooltip of a control, in the look of the server rail's: the action
 * in bold, its shortcut or a detail muted beneath, above the control. A
 * pointer resting on it shows it after a moment, keyboard focus at once;
 * Esc puts it away (tooltipEscape), as does leaving. It is drawn where
 * the control is seen: in its modal dialog or fullscreen (tooltipHost).
 * Screen readers get the same from the control's name and
 * `aria-keyshortcuts`, so the tooltip itself is hidden from them.
 *
 * The control spreads `trigger`; `tooltip` goes next to it.
 */
export function useTooltip({
  label,
  detail,
  disabled = false,
}: {
  label: string;
  detail?: string | null;
  /** While the control's own popover or menu is open. */
  disabled?: boolean;
}): { trigger: TooltipTrigger; tooltip: ReactNode } {
  const { trigger, at, hide } = useTip();
  return {
    trigger,
    tooltip:
      at && !disabled ? (
        <Tip at={at} hide={hide}>
          <strong>{label}</strong>
          {detail ? <span>{detail}</span> : null}
        </Tip>
      ) : null,
  };
}
