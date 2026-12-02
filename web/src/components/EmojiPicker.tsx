import { type KeyboardEvent, useId, useMemo, useRef, useState } from "react";
import { useT } from "../i18n/catalog.ts";
import { emoji as catalog } from "../i18n/catalogs/emoji.ts";
import { useCurrentLocale } from "../i18n/locale.ts";
import data from "../messages/emoji-data.json";
import {
  FREQUENT_MAX,
  rankEmoji,
  useEmojiUsage,
} from "../messages/emojiUsage.ts";
import { gridStep } from "./emojiGrid.ts";
import { useEmojiNames } from "./emojiNames.ts";
import { useMissingEmoji } from "./emojiSupport.ts";
import { Input } from "./ui/Input.tsx";
import { Select } from "./ui/Select.tsx";

const groups = [...new Set(data.emoji.map((entry) => entry.group))];
const allEmoji = data.emoji.map((entry) => entry.emoji);

/** Columns of a CSS grid as laid out now (the classes change them by width). */
function columnsOf(grid: HTMLElement | null): number {
  if (!grid) return 1;
  const tracks = getComputedStyle(grid).gridTemplateColumns;
  return tracks === "none" ? 1 : tracks.split(" ").length;
}

/**
 * The emoji picker of the composer and of the reactions. `keepOpen` is true
 * for a pick with Shift held (click or Enter): the caller then leaves the
 * picker open for the next one. The picker counts no use itself; the caller
 * knows whether a pick inserts, adds a reaction or takes one back.
 */
export default function EmojiPicker({
  onSelect,
}: {
  onSelect: (emoji: string, keepOpen: boolean) => void;
}) {
  const t = useT(catalog);
  // English names once they are loaded; German until then.
  const names = useEmojiNames(useCurrentLocale());
  const entries = useMemo(
    () =>
      names
        ? data.emoji.map((entry) => {
            const [label, keywords] = names.emoji[entry.emoji] ?? [
              entry.label,
              entry.keywords,
            ];
            return { ...entry, label, keywords };
          })
        : data.emoji,
    [names],
  );
  const id = useId();
  const [query, setQuery] = useState("");
  const [group, setGroup] = useState("");
  const [limit, setLimit] = useState(80);
  // Taken once when the picker opens: with Shift it stays open, and a
  // section that reordered under the pointer would send the next click to
  // another emoji.
  const [ranked] = useState(() =>
    rankEmoji(useEmojiUsage.getState().usage, "all", FREQUENT_MAX, Date.now()),
  );
  // The cell that is in the tab order (roving tabindex), counted across the
  // section and the grid.
  const [active, setActive] = useState(0);
  const searchRef = useRef<HTMLInputElement>(null);
  const wrapperRef = useRef<HTMLDivElement>(null);
  const gridRef = useRef<HTMLDivElement>(null);
  // Emoji newer than this device's emoji font would show as empty boxes.
  const missing = useMissingEmoji(allEmoji, data.version);
  const matches = useMemo(() => {
    const terms = query.trim().toLocaleLowerCase().split(/\s+/).filter(Boolean);
    return entries.filter(
      (entry) =>
        !missing.has(entry.emoji) &&
        (!group || entry.group === group) &&
        terms.every((term) =>
          `${entry.emoji} ${entry.label} ${entry.keywords.join(" ")}`
            .toLocaleLowerCase()
            .includes(term),
        ),
    );
  }, [entries, query, group, missing]);
  // Only emoji the data knows and this device draws: a history from older
  // data or another emoji font must not leave an empty box.
  const frequent = useMemo(() => {
    const byEmoji = new Map(entries.map((entry) => [entry.emoji, entry]));
    return ranked.flatMap((emoji) => {
      const entry = byEmoji.get(emoji);
      return entry && !missing.has(emoji) ? [entry] : [];
    });
  }, [entries, ranked, missing]);
  // A search or a category asks for something else.
  const shownFrequent = query.trim() === "" && group === "" ? frequent : [];
  const shown = matches.slice(0, limit);
  const cells = [...shownFrequent, ...shown];
  const current = Math.min(active, Math.max(0, cells.length - 1));

  const focusCell = (index: number) => {
    setActive(index);
    wrapperRef.current
      ?.querySelector<HTMLElement>(`[data-cell="${index}"]`)
      ?.focus();
  };
  const onGridKey = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.ctrlKey || event.altKey || event.metaKey) return;
    const index = Number((event.target as HTMLElement).dataset.cell);
    if (!Number.isInteger(index) || !cells[index]) return;
    if (event.key === "Enter") {
      event.preventDefault();
      onSelect(cells[index].emoji, event.shiftKey);
      return;
    }
    const next = gridStep(
      event.key,
      index,
      [shownFrequent.length, shown.length],
      columnsOf(gridRef.current),
    );
    if (next === null) return;
    event.preventDefault();
    if (next < 0) searchRef.current?.focus();
    else focusCell(next);
  };
  const onSearchKey = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.nativeEvent.isComposing) return;
    // Ctrl, Alt and Meta chords are the browser's and the system's.
    if (event.ctrlKey || event.altKey || event.metaKey) return;
    if (event.key === "ArrowDown" && cells.length > 0) {
      event.preventDefault();
      focusCell(0);
    } else if (event.key === "Enter") {
      event.preventDefault();
      if (cells.length > 0) onSelect(cells[0].emoji, event.shiftKey);
    }
  };
  const cell = (entry: (typeof cells)[number], index: number) => (
    <button
      key={`${index < shownFrequent.length ? "f" : "g"}-${entry.emoji}`}
      type="button"
      title={entry.label}
      aria-label={entry.label}
      data-cell={index}
      tabIndex={index === current ? 0 : -1}
      onClick={(event) => {
        setActive(index);
        onSelect(entry.emoji, event.shiftKey);
      }}
      className="min-h-11 min-w-11 rounded text-2xl hover:bg-neutral-100 focus-visible:outline-2 dark:hover:bg-neutral-800"
    >
      <span aria-hidden="true">{entry.emoji}</span>
    </button>
  );
  return (
    <div className="flex flex-col gap-3">
      <label htmlFor={`${id}-search`} className="text-sm font-medium">
        {t("picker.search")}
      </label>
      <Input
        id={`${id}-search`}
        type="search"
        value={query}
        ref={searchRef}
        onChange={(event) => {
          setQuery(event.target.value);
          setLimit(80);
          setActive(0);
        }}
        onKeyDown={onSearchKey}
        autoFocus
      />
      <label htmlFor={`${id}-group`} className="text-sm font-medium">
        {t("picker.group")}
      </label>
      <Select
        id={`${id}-group`}
        value={group}
        onChange={(event) => {
          setGroup(event.target.value);
          setLimit(80);
          setActive(0);
        }}
      >
        <option value="">{t("picker.allGroups")}</option>
        {groups.map((value) => (
          <option key={value} value={value}>
            {names?.groups[value] ?? value}
          </option>
        ))}
      </Select>
      <p role="status" className="text-xs text-neutral-500">
        {t("picker.found", { count: matches.length })}
      </p>
      <div
        ref={wrapperRef}
        className="flex max-h-[40dvh] flex-col gap-2 overflow-y-auto"
        onKeyDown={onGridKey}
      >
        {shownFrequent.length > 0 && (
          <>
            <h3
              id={`${id}-frequent`}
              className="text-xs font-medium text-neutral-500"
            >
              {t("picker.frequent")}
            </h3>
            <div
              role="group"
              aria-labelledby={`${id}-frequent`}
              className="grid grid-cols-5 gap-1 min-[380px]:grid-cols-6 sm:grid-cols-8"
            >
              {shownFrequent.map((entry, index) => cell(entry, index))}
            </div>
          </>
        )}
        <div
          ref={gridRef}
          className="grid grid-cols-5 gap-1 min-[380px]:grid-cols-6 sm:grid-cols-8"
          aria-label={t("picker.gridLabel")}
        >
          {shown.map((entry, index) =>
            cell(entry, shownFrequent.length + index),
          )}
        </div>
      </div>
      {matches.length > limit && (
        <button
          type="button"
          onClick={() => setLimit(limit + 80)}
          className="rounded border px-3 py-2 text-sm"
        >
          {t("picker.more")}
        </button>
      )}
      <a
        href="/emoji-license.txt"
        target="_blank"
        rel="noreferrer"
        className="text-xs text-neutral-500 underline"
      >
        {t("picker.licence", { version: data.version, cldr: data.cldr })}
      </a>
    </div>
  );
}
