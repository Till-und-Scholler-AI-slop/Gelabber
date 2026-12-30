import { useRef, useState } from "react";

import { MoreIcon } from "./Icons.tsx";
import { RowMenu } from "./RowMenu.tsx";
import type { MenuEntry } from "./rowMenuEntries.ts";
import { IconButton } from "./ui/IconButton.tsx";

/** "…" at the end of a row or a head, and its menu of what is needed
 * rarely. */
export function MoreButton({
  label,
  entries,
  disabled,
}: {
  /** Names the button and its menu. */
  label: string;
  entries: MenuEntry[];
  disabled?: boolean;
}) {
  const button = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  return (
    <>
      <IconButton
        ref={button}
        size="sm"
        label={label}
        icon={<MoreIcon size={18} />}
        disabled={disabled}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen((value) => !value)}
      />
      <RowMenu
        open={open}
        onClose={() => setOpen(false)}
        anchor={button}
        label={label}
        entries={entries}
      />
    </>
  );
}
