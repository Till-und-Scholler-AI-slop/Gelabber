import { useRef, useState, type ReactNode } from "react";

import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { fingerTap } from "./fingerTap.ts";
import { formatFull } from "./messageTime.ts";
import { Popover } from "./ui/Popover.tsx";

/** When a message was written. Hovering shows the full date, and so does a
 * finger's tap, until the next one (GEL-343). */
export function MessageTime({
  at,
  id,
  className,
  clock,
  children,
}: {
  at: string;
  id?: string;
  className?: string;
  /** The time of day alone, for the compact display's column (chat.css). */
  clock?: string;
  children: ReactNode;
}) {
  const t = useT(chat);
  const anchor = useRef<HTMLTimeElement>(null);
  const [open, setOpen] = useState(false);
  const full = formatFull(at);
  const close = () => setOpen(false);
  return (
    <>
      <time
        ref={anchor}
        id={id}
        dateTime={at}
        title={full}
        className={className}
        data-clock={clock}
        data-tap
        {...fingerTap(() => setOpen((was) => !was))}
      >
        {children}
      </time>
      {/* Not mounted while closed: every row has a time. */}
      {open ? (
        <Popover
          open
          onClose={close}
          anchor={anchor}
          label={t("time.at")}
          sheet={false}
          className="lr-role-card"
        >
          <p className="lr-role-card__name" onClick={close}>
            {full}
          </p>
        </Popover>
      ) : null}
    </>
  );
}
