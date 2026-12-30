import { useRef, type ReactNode } from "react";

import { nextChipIndex } from "./chipKeys.ts";
import "./ui.css";

export type StripOption<T extends string> = {
  value: T;
  label: ReactNode;
  disabled?: boolean;
};

/**
 * One of a few short values, side by side and joined: a radio group with a
 * single Tab stop, where the arrow keys move and select. For values that need
 * more than a word or two, `Choices`.
 */
export function Strip<T extends string>({
  label,
  options,
  value,
  onChange,
  fill = false,
  className,
}: {
  /** Names the group for assistive technology. */
  label: string;
  options: readonly StripOption<T>[];
  value: T | null;
  onChange: (value: T) => void;
  /** As wide as its place, the cells alike. */
  fill?: boolean;
  className?: string;
}) {
  const cells = useRef<(HTMLButtonElement | null)[]>([]);
  const selected = options.findIndex((option) => option.value === value);
  const tabStop =
    selected >= 0 ? selected : options.findIndex((option) => !option.disabled);
  return (
    <div
      role="radiogroup"
      aria-label={label}
      className={["ui-strip", fill ? "ui-strip--fill" : null, className]
        .filter(Boolean)
        .join(" ")}
    >
      {options.map((option, index) => (
        <button
          key={option.value}
          ref={(element) => {
            cells.current[index] = element;
          }}
          type="button"
          role="radio"
          aria-checked={index === selected}
          tabIndex={index === tabStop ? 0 : -1}
          disabled={option.disabled}
          onClick={() => onChange(option.value)}
          onKeyDown={(event) => {
            const next = nextChipIndex(
              event.key,
              index,
              options.map((o) => Boolean(o.disabled)),
            );
            if (next === null) return;
            event.preventDefault();
            onChange(options[next].value);
            cells.current[next]?.focus();
          }}
        >
          {option.label}
        </button>
      ))}
    </div>
  );
}
