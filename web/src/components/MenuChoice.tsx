// One of a few, as a word with an arrow: where to search, the order of a list.
import { useRef, useState } from "react";

import { ChevronIcon } from "./Icons.tsx";
import { RowMenu } from "./RowMenu.tsx";
import type { LeafEntry } from "./rowMenuEntries.ts";

export function MenuChoice<T extends string>({
  label,
  options,
  value,
  onChange,
}: {
  /** What is chosen, such as "Reihenfolge". */
  label: string;
  options: readonly { value: T; label: string }[];
  value: T;
  onChange: (value: T) => void;
}) {
  const chosen = options.find((option) => option.value === value)?.label ?? "";
  return (
    <MenuWord
      label={`${label}: ${chosen}`}
      word={chosen}
      entries={options.map((option) => ({
        kind: "radio",
        label: option.label,
        checked: option.value === value,
        onSelect: () => onChange(option.value),
      }))}
    />
  );
}

/** A word with an arrow that opens a menu. */
export function MenuWord({
  label,
  word,
  entries,
}: {
  label: string;
  word: string;
  entries: LeafEntry[];
}) {
  const anchor = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  return (
    <>
      <button
        ref={anchor}
        type="button"
        className="lr-menu-word"
        aria-label={label}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen((was) => !was)}
      >
        {word}
        <ChevronIcon size={12} />
      </button>
      {open ? (
        <RowMenu
          open
          onClose={() => setOpen(false)}
          anchor={anchor}
          label={label}
          entries={entries}
        />
      ) : null}
    </>
  );
}
