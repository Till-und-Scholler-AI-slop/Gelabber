// The arrow beside the composer's send button (GEL-96), which a right click
// on the send button opens too: when the message goes out.

import { useRef, useState, type PointerEvent, type ReactNode } from "react";

import { ChevronIcon } from "../components/Icons.tsx";
import { formatMoment } from "../components/messageTime.ts";
import { RowMenu } from "../components/RowMenu.tsx";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { formatTime } from "../i18n/format.ts";
import { useScheduled } from "./queries.ts";
import { schedulePresets } from "./times.ts";
import "./scheduled.css";

export function ScheduleSend({
  disabled,
  withGif,
  onPointerDown,
  onSchedule,
  onPick,
  children,
}: {
  /** There is no message to schedule. */
  disabled: boolean;
  /** A GIF is attached, which cannot be scheduled. */
  withGif: boolean;
  onPointerDown: (event: PointerEvent<HTMLButtonElement>) => void;
  onSchedule: (sendAt: Date) => void;
  /** Opens the time dialog. */
  onPick: () => void;
  /** The send button. */
  children: ReactNode;
}) {
  const t = useT(chat);
  const { data } = useScheduled();
  const arrow = useRef<HTMLButtonElement>(null);
  // The menu's presets count from when it opened.
  const [menu, setMenu] = useState<Date | null>(null);
  const blocked = disabled || withGif;
  const open = () => setMenu(new Date());
  const label = withGif ? t("schedule.noGif") : t("schedule.open");
  return (
    <span
      className="lr-composer-send-group"
      onContextMenu={(event) => {
        // Not from the menu, whose events come up here too.
        if (!event.currentTarget.contains(event.target as Node)) return;
        if (!data || blocked) return;
        event.preventDefault();
        open();
      }}
    >
      {children}
      {data ? (
        <button
          ref={arrow}
          type="button"
          className="lr-composer-schedule"
          // Focusable with a GIF, so the reason can be read.
          disabled={disabled}
          aria-disabled={withGif || undefined}
          aria-label={t("schedule.open")}
          aria-description={withGif ? label : undefined}
          title={label}
          aria-haspopup="menu"
          aria-expanded={menu !== null}
          onPointerDown={onPointerDown}
          onClick={() => {
            if (menu) setMenu(null);
            else if (!blocked) open();
          }}
        >
          <ChevronIcon size={14} />
        </button>
      ) : null}
      <RowMenu
        open={menu !== null}
        onClose={() => setMenu(null)}
        anchor={arrow}
        label={t("schedule.menu")}
        placement="top-end"
        entries={[
          ...(menu ? schedulePresets(menu) : []).map(({ key, at }) => ({
            kind: "item" as const,
            label: t(`schedule.${key}`, { time: formatTime(at) }),
            detail: formatMoment(at.getTime() / 1000, "f"),
            onSelect: () => onSchedule(at),
          })),
          {
            kind: "item" as const,
            label: t("schedule.pick"),
            onSelect: onPick,
          },
        ]}
      />
    </span>
  );
}
