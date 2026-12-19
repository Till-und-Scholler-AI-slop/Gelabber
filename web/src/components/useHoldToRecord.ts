import {
  useEffect,
  useRef,
  useState,
  type PointerEvent,
  type SyntheticEvent,
} from "react";

/** A press shorter than this is a tap. */
const HOLD_MS = 250;
/** Letting go this far from where the finger came down discards. */
const AWAY_PX = 80;

type Press = {
  pointerId: number;
  x: number;
  y: number;
  /** Null once the press has become a hold. */
  timer: ReturnType<typeof setTimeout> | null;
};

/** A finger held on the button it spreads `props` on. Mouse, pen, keyboard
 *  and screen reader are left alone: they click. */
export function useHoldToRecord({
  disabled,
  onHold,
  onRelease,
  onCancel,
  onTap,
}: {
  disabled: boolean;
  onHold: () => void;
  /** The finger let go, `away` from the button or on it. */
  onRelease: (away: boolean) => void;
  /** The system took the finger away: a gesture, a prompt. */
  onCancel: () => void;
  onTap: () => void;
}) {
  const press = useRef<Press | null>(null);
  // The click that follows the press is not another one.
  const swallow = useRef(false);
  const [hold, setHold] = useState<"none" | "on" | "away">("none");

  /** Ends the press; null if this pointer has none. */
  const end = (pointerId: number) => {
    const ended = press.current;
    if (ended?.pointerId !== pointerId) return null;
    press.current = null;
    if (ended.timer) clearTimeout(ended.timer);
    setHold("none");
    return ended;
  };
  const isAway = (from: Press, event: PointerEvent) =>
    Math.hypot(event.clientX - from.x, event.clientY - from.y) >= AWAY_PX;

  useEffect(
    () => () => {
      if (press.current?.timer) clearTimeout(press.current.timer);
      press.current = null;
    },
    [],
  );

  return {
    hold,
    /** Lets go of a finger that may never come up here. */
    drop: () => {
      if (press.current) end(press.current.pointerId);
    },
    props: {
      onPointerDown: (event: PointerEvent) => {
        if (event.pointerType !== "touch" || !event.isPrimary) return;
        swallow.current = !disabled;
        if (disabled) return;
        const started: Press = {
          pointerId: event.pointerId,
          x: event.clientX,
          y: event.clientY,
          timer: setTimeout(() => {
            started.timer = null;
            setHold("on");
            onHold();
          }, HOLD_MS),
        };
        press.current = started;
      },
      onPointerMove: (event: PointerEvent) => {
        const held = press.current;
        if (held?.pointerId !== event.pointerId || held.timer) return;
        setHold(isAway(held, event) ? "away" : "on");
      },
      onPointerUp: (event: PointerEvent) => {
        const ended = end(event.pointerId);
        if (!ended) return;
        if (ended.timer) onTap();
        else onRelease(isAway(ended, event));
      },
      onPointerCancel: (event: PointerEvent) => {
        if (end(event.pointerId)?.timer === null) onCancel();
      },
      onTouchEnd: (event: SyntheticEvent) => {
        if (swallow.current && event.cancelable) event.preventDefault();
      },
      onContextMenu: (event: SyntheticEvent) => {
        if (press.current) event.preventDefault();
      },
    },
  };
}
