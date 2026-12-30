import { useEffect, useId, useState, type ReactNode } from "react";

import { useT } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { CheckIcon, SearchIcon } from "./Icons.tsx";
import { Input } from "./ui/Input.tsx";
import "./shell.css";

export type PickerOption<T> = {
  id: string;
  value: T;
  /** Read out and shown as the option's name. */
  label: string;
  /** Where it is, muted at the end of the row. */
  detail?: string | null;
  /** A second line: what picking it means. */
  note?: string | null;
  icon: ReactNode;
  /** Badges after the name. */
  trailing?: ReactNode;
  /** In a list where several can be picked: whether this one is. Picking it
   * again takes it back. */
  checked?: boolean;
  disabled?: boolean;
};

/**
 * A search field over a list to pick from (combobox and listbox): ↑ and ↓
 * move the highlight, Enter picks it, a click or tap picks any option. The
 * caller filters `options` by `query`.
 */
export function Picker<T>({
  label,
  placeholder,
  filters,
  query,
  onQuery,
  options,
  onPick,
  empty,
  busy = false,
  autoFocus,
}: {
  label: string;
  placeholder: string;
  /** What the search can be kept to: a button in the field each, which
   * puts its sign before the words, as typing it does. */
  filters?: readonly { sign: string; label: string }[];
  query: string;
  onQuery: (query: string) => void;
  options: readonly PickerOption<T>[];
  onPick: (option: PickerOption<T>) => void;
  /** Shown instead of the list when nothing matches. */
  empty: ReactNode;
  /** A pick is on its way: picking again waits. */
  busy?: boolean;
  /** Takes the focus as it appears in a dialog already open. */
  autoFocus?: boolean;
}) {
  const t = useT(shell);
  const id = useId();
  const listId = `${id}-list`;
  const [active, setActive] = useState(0);
  const current = Math.min(active, options.length - 1);
  const activeOption = current >= 0 ? options[current] : undefined;
  const optionId = (option: PickerOption<T>) => `${id}-${option.id}`;

  useEffect(() => {
    if (!activeOption) return;
    document
      .getElementById(`${id}-${activeOption.id}`)
      ?.scrollIntoView({ block: "nearest" });
  }, [id, activeOption]);

  const several = options.some((option) => option.checked !== undefined);

  const pick = (option: PickerOption<T> | undefined) => {
    if (option && !option.disabled && !busy) onPick(option);
  };

  return (
    <div className="shell-picker">
      <label htmlFor={`${id}-field`} className="sr-only">
        {label}
      </label>
      <div className="shell-picker-field">
        <SearchIcon size={18} />
        <Input
          id={`${id}-field`}
          type="search"
          autoFocus={autoFocus}
          role="combobox"
          aria-expanded={options.length > 0}
          aria-controls={listId}
          aria-autocomplete="list"
          aria-activedescendant={
            activeOption ? optionId(activeOption) : undefined
          }
          aria-busy={busy || undefined}
          autoComplete="off"
          spellCheck={false}
          enterKeyHint="go"
          placeholder={placeholder}
          value={query}
          onChange={(event) => {
            onQuery(event.target.value);
            setActive(0);
          }}
          onKeyDown={(event) => {
            if (event.key === "ArrowDown" || event.key === "ArrowUp") {
              event.preventDefault();
              const step = event.key === "ArrowDown" ? 1 : -1;
              setActive(
                Math.max(0, Math.min(options.length - 1, current + step)),
              );
            } else if (event.key === "Enter") {
              event.preventDefault();
              pick(activeOption);
            }
          }}
        />
        {filters?.map(({ sign, label: name }) => {
          const on = query.startsWith(sign);
          return (
            <button
              key={sign}
              type="button"
              aria-pressed={on}
              aria-label={name}
              title={name}
              onClick={() => {
                const words = filters.some((f) => query.startsWith(f.sign))
                  ? query.slice(1)
                  : query;
                onQuery(on ? words : sign + words);
                setActive(0);
                document.getElementById(`${id}-field`)?.focus();
              }}
            >
              {sign}
            </button>
          );
        })}
      </div>
      {options.length > 0 ? (
        <ul
          id={listId}
          role="listbox"
          aria-label={label}
          aria-multiselectable={several || undefined}
          className="shell-picker-list"
        >
          {options.map((option, index) => (
            <li
              key={option.id}
              id={optionId(option)}
              role="option"
              aria-selected={option.checked ?? index === current}
              aria-disabled={option.disabled || undefined}
              className={`shell-picker-option${index === current ? " is-active" : ""}`}
              onPointerMove={() => setActive(index)}
              // Keeps focus (and the keyboard on a phone) in the field.
              onPointerDown={(event) => event.preventDefault()}
              onClick={() => pick(option)}
            >
              <span className="shell-picker-icon">{option.icon}</span>
              <span className="shell-picker-text">
                <span className="shell-picker-label">{option.label}</span>
                {option.detail ? (
                  <span className="shell-picker-detail">{option.detail}</span>
                ) : null}
                {option.note ? (
                  <span className="shell-picker-note">{option.note}</span>
                ) : null}
              </span>
              {option.trailing}
              {option.checked ? (
                <span className="shell-picker-check">
                  <CheckIcon size={16} />
                </span>
              ) : null}
            </li>
          ))}
        </ul>
      ) : null}
      {/* Read out as the list changes: how many match, or why none does. */}
      <p
        className={options.length > 0 ? "sr-only" : "shell-picker-empty"}
        role="status"
      >
        {options.length > 0
          ? t("picker.matches", { count: options.length })
          : empty}
      </p>
    </div>
  );
}
