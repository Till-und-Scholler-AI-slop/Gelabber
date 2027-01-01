import type { ReactNode } from "react";

import { EmojiPickerLoader } from "./ReactionBar.tsx";
import "./tray.css";

/** What a text field grows by to pick from: emoji or GIFs. Esc closes it. */
export function Tray({
  label,
  onClose,
  children,
}: {
  label: string;
  onClose: () => void;
  children: ReactNode;
}) {
  return (
    <div
      role="group"
      aria-label={label}
      className="lr-tray"
      onKeyDown={(event) => {
        // Enter in its search would send the form the field is in.
        if (event.key === "Enter" && event.target instanceof HTMLInputElement)
          event.preventDefault();
        if (event.key !== "Escape" || event.defaultPrevented) return;
        event.preventDefault();
        event.stopPropagation();
        onClose();
      }}
    >
      {children}
    </div>
  );
}

export function EmojiTray({
  onSelect,
  ...tray
}: {
  label: string;
  onClose: () => void;
  onSelect: (emoji: string, keepOpen: boolean) => void;
}) {
  return (
    <Tray {...tray}>
      <EmojiPickerLoader onSelect={onSelect} />
    </Tray>
  );
}
