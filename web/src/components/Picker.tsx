import {
  defaultRangeExtractor,
  useVirtualizer,
  type VirtualItem,
} from "@tanstack/react-virtual";
import {
  Fragment,
  useEffect,
  useId,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { useT } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { CheckIcon, SearchIcon } from "./Icons.tsx";
import { Input } from "./ui/Input.tsx";
import { useMediaQuery } from "./useMediaQuery.ts";
import "./shell.css";

/** Up to this many options every row is in the page. Of more, only those near
 * the view are, as in the member list (MemberPanel). */
const ALL_ROWS_MAX = 100;

/** Heights of `.shell-picker-option` before a row is measured: with one line,
 * with a note below it, and under a finger. */
const ROW_HEIGHT = 34;
const NOTED_ROW_HEIGHT = 40.6;
const TOUCH_ROW_HEIGHT = 48;
/** Above and below the rows, `.shell-picker-list`. */
const LIST_PADDING = 4;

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

  const list = useRef<HTMLUListElement>(null);
  const touch = useMediaQuery("(pointer: coarse)");
  const virtual = options.length > ALL_ROWS_MAX;
  const guessedHeight = (index: number) =>
    touch
      ? TOUCH_ROW_HEIGHT
      : options[index]?.note
        ? NOTED_ROW_HEIGHT
        : ROW_HEIGHT;
  // eslint-disable-next-line react-hooks/incompatible-library
  const virtualizer = useVirtualizer<HTMLUListElement, HTMLLIElement>({
    enabled: virtual,
    count: options.length,
    getScrollElement: () => list.current,
    estimateSize: guessedHeight,
    getItemKey: (index) => options[index]?.id ?? index,
    // Not rounded, as by default: the drawn rows stand between gaps as high
    // as the others, and half a pixel each adds up to a row out of place. In
    // a dialog still closed a row has no height: keep the guess.
    measureElement: (element, entry, instance) =>
      (entry?.borderBoxSize[0]?.blockSize ??
        Number.parseFloat(getComputedStyle(element).height)) ||
      guessedHeight(instance.indexFromElement(element)),
    overscan: 10,
    scrollMargin: LIST_PADDING,
    // The highlighted row stays: the field points at it, and it is scrolled
    // to from wherever the list is.
    rangeExtractor: (range) => {
      const shown = defaultRangeExtractor(range);
      return current < 0 || shown.includes(current)
        ? shown
        : [...shown, current].sort((a, b) => a - b);
    },
    // The first rows render before the list is measured.
    initialRect: { width: 0, height: 400 },
  });

  useEffect(() => {
    if (!activeOption) return;
    if (virtual) {
      virtualizer.scrollToIndex(current);
      return;
    }
    document
      .getElementById(`${id}-${activeOption.id}`)
      ?.scrollIntoView({ block: "nearest" });
  }, [id, activeOption, current, virtual, virtualizer]);

  const several = options.some((option) => option.checked !== undefined);

  const pick = (option: PickerOption<T> | undefined) => {
    if (option && !option.disabled && !busy) onPick(option);
  };

  const row = (option: PickerOption<T>, index: number) => (
    <li
      key={option.id}
      id={optionId(option)}
      ref={virtual ? virtualizer.measureElement : undefined}
      data-index={virtual ? index : undefined}
      role="option"
      aria-selected={option.checked ?? index === current}
      aria-setsize={virtual ? options.length : undefined}
      aria-posinset={virtual ? index + 1 : undefined}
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
  );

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
          ref={list}
          id={listId}
          role="listbox"
          aria-label={label}
          aria-multiselectable={several || undefined}
          className="shell-picker-list"
          // The virtualizer keeps the view in place itself.
          style={virtual ? { overflowAnchor: "none" } : undefined}
        >
          {virtual ? (
            <VirtualRows
              items={virtualizer.getVirtualItems()}
              end={LIST_PADDING + virtualizer.getTotalSize()}
            >
              {(index) => row(options[index], index)}
            </VirtualRows>
          ) : (
            options.map(row)
          )}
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

/** The drawn rows of a long list, with gaps as high as the rows between them
 * and after them, up to `end`. */
function VirtualRows({
  items,
  end,
  children,
}: {
  items: readonly VirtualItem[];
  end: number;
  children: (index: number) => ReactNode;
}) {
  const gap = (height: number) =>
    height > 0 ? <li aria-hidden="true" style={{ height }} /> : null;
  return (
    <>
      {items.map((item, at) => (
        <Fragment key={item.key}>
          {gap(item.start - (items[at - 1]?.end ?? LIST_PADDING))}
          {children(item.index)}
        </Fragment>
      ))}
      {gap(end - (items.at(-1)?.end ?? LIST_PADDING))}
    </>
  );
}
