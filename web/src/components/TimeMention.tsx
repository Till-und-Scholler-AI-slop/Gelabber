import { useEffect, useRef, useState } from "react";

import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { useCurrentLocale } from "../i18n/locale.ts";
import type { TimeStyle } from "../messages/markdown.ts";
import { longPressGesture, swallowNextClick } from "./longPress.ts";
import { formatMoment, formatMomentFull } from "./messageTime.ts";
import { Popover } from "./ui/Popover.tsx";

/** Now, again every minute while `ticking`. */
function useMinute(ticking: boolean): Date {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    if (!ticking) return;
    const timer = window.setInterval(() => setNow(new Date()), 60_000);
    return () => window.clearInterval(timer);
  }, [ticking]);
  return now;
}

/** A time in a message (GEL-338), in the reader's time zone and language.
 * Hovering shows the full date with the time zone; a click or a long press
 * opens it, for a screen without a pointer. */
export function TimeMention({
  at,
  style,
  interactive,
}: {
  /** Unix seconds. */
  at: number;
  style: TimeStyle;
  interactive: boolean;
}) {
  const t = useT(chat);
  useCurrentLocale();
  const now = useMinute(style === "R");
  const [open, setOpen] = useState(false);
  const anchor = useRef<HTMLButtonElement>(null);
  const [gesture] = useState(() =>
    longPressGesture(() => {
      swallowNextClick();
      setOpen(true);
    }),
  );
  const text = (
    <time dateTime={new Date(at * 1000).toISOString()}>
      {formatMoment(at, style, now)}
    </time>
  );
  if (!interactive) return <span className="lr-md-time">{text}</span>;
  const full = formatMomentFull(at);
  return (
    <>
      <button
        ref={anchor}
        type="button"
        className="lr-md-time"
        title={full}
        aria-haspopup="dialog"
        aria-expanded={open}
        onPointerDown={(event) => {
          if (event.pointerType === "mouse") return;
          // The message's own long press opens its actions.
          event.stopPropagation();
          gesture.down({
            pointerType: event.pointerType,
            isPrimary: event.isPrimary,
            x: event.clientX,
            y: event.clientY,
          });
        }}
        onPointerMove={(event) =>
          gesture.move({ x: event.clientX, y: event.clientY })
        }
        onPointerUp={gesture.end}
        onPointerCancel={gesture.end}
        onPointerLeave={gesture.end}
        onClick={(event) => {
          // Not a click on the message row.
          event.stopPropagation();
          setOpen((was) => !was);
        }}
      >
        {text}
      </button>
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchor={anchor}
        label={t("time.full")}
        className="lr-role-card"
      >
        <p className="lr-role-card__name">{full}</p>
      </Popover>
    </>
  );
}
