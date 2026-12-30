// When the message goes out (GEL-96): a right click or a held finger on the
// composer's send button.

import { useRef, useState, type ReactNode } from "react";

import { formatMoment } from "../components/messageTime.ts";
import { RowMenu } from "../components/RowMenu.tsx";
import { useHoldMenu } from "../components/useHoldMenu.ts";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { formatTime } from "../i18n/format.ts";
import { schedulePresets } from "./times.ts";
import "./scheduled.css";

export function ScheduleSend({
  disabled,
  onSchedule,
  onPick,
  children,
}: {
  /** There is no message to schedule, or it cannot wait. */
  disabled: boolean;
  onSchedule: (sendAt: Date) => void;
  /** Opens the time dialog. */
  onPick: () => void;
  /** The send button. */
  children: ReactNode;
}) {
  const t = useT(chat);
  const group = useRef<HTMLSpanElement>(null);
  // The menu's presets count from when it opened.
  const [menu, setMenu] = useState<Date | null>(null);
  const open = () => setMenu(new Date());
  const hold = useHoldMenu(disabled ? undefined : open);
  return (
    <span
      ref={group}
      className="lr-composer-send-group"
      {...hold}
      onContextMenu={(event) => {
        // Not from the menu, whose events come up here too.
        if (!event.currentTarget.contains(event.target as Node)) return;
        if (disabled) return;
        event.preventDefault();
        open();
      }}
    >
      {children}
      <RowMenu
        open={menu !== null}
        onClose={() => setMenu(null)}
        anchor={group}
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
