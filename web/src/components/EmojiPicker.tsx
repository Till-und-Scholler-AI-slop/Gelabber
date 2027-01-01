import { defaultRangeExtractor, useVirtualizer } from "@tanstack/react-virtual";
import {
  type KeyboardEvent,
  useCallback,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { flushSync } from "react-dom";

import { useT } from "../i18n/catalog.ts";
import { emoji as catalog } from "../i18n/catalogs/emoji.ts";
import { useCurrentLocale } from "../i18n/locale.ts";
import {
  allEmoji,
  emojiEntries,
  findGlyphs,
  variantsOf,
  version,
  type EmojiEntry,
  type Glyph,
} from "../messages/emojiData.ts";
import { skinIn, useEmojiTone } from "../messages/emojiTone.ts";
import {
  FREQUENT_MAX,
  rankEmoji,
  useEmojiUsage,
} from "../messages/emojiUsage.ts";
import { searchServerEmoji } from "../messages/emojiCodes.ts";
import { emojiToken } from "../messages/serverEmoji.ts";
import type { ServerEmoji } from "../servers/types.ts";
import { dialogFocusWhen } from "./dialogFocus.ts";
import {
  gridRows,
  gridStep,
  HEADING_HEIGHT,
  ROW_HEIGHT,
  rowOfCell,
} from "./emojiGrid.ts";
import { useEmojiNames, type EmojiNames } from "./emojiNames.ts";
import { useMissingEmoji } from "./emojiSupport.ts";
import { EmojiToneButton } from "./EmojiToneButton.tsx";
import {
  BallIcon,
  BulbIcon,
  CarIcon,
  ClockIcon,
  CupIcon,
  FlagIcon,
  HeartIcon,
  ImageIcon,
  LeafIcon,
  SearchIcon,
  SmileIcon,
  UsersIcon,
} from "./Icons.tsx";
import { useServerEmoji } from "./serverEmojiContext.ts";
import { Input } from "./ui/Input.tsx";
import { useMediaQuery } from "./useMediaQuery.ts";
import "./emojiPicker.css";

/** The narrowest a cell gets. */
const CELL_WIDTH = 38;

const SERVER = "server";
const FREQUENT = "frequent";

/** By section: the server's own emoji, those used most and the data's
 * groups. */
const ICONS: Record<string, typeof SmileIcon> = {
  [SERVER]: ImageIcon,
  [FREQUENT]: ClockIcon,
  "Gesichter und Gefühle": SmileIcon,
  "Menschen und Körper": UsersIcon,
  "Tiere und Natur": LeafIcon,
  "Essen und Trinken": CupIcon,
  "Reisen und Orte": CarIcon,
  Aktivitäten: BallIcon,
  Dinge: BulbIcon,
  Symbole: HeartIcon,
  Flaggen: FlagIcon,
};

const groups = [...new Set(emojiEntries.map((entry) => entry.group))];

/** A server's own emoji has a picture; its `emoji` is the token. */
type Cell = Glyph & { picture?: string };
/** `title` null: a search's matches, under no heading. */
type Section = { id: string; title: string | null; cells: Cell[] };

const ownCell = (emoji: ServerEmoji): Cell => ({
  emoji: emojiToken(emoji),
  label: `:${emoji.name}:`,
  picture: emoji.url,
});

function inLanguage(names: EmojiNames | null): readonly EmojiEntry[] {
  if (!names) return emojiEntries;
  const named = (glyph: Glyph): Glyph => ({
    emoji: glyph.emoji,
    label: names.emoji[glyph.emoji]?.[0] ?? glyph.label,
  });
  return emojiEntries.map((entry) => ({
    ...named(entry),
    group: entry.group,
    keywords: names.emoji[entry.emoji]?.[1] ?? entry.keywords,
    skins: entry.skins?.map(named),
    mixed: entry.mixed?.map(named),
  }));
}

/**
 * The emoji picker of the composer and of the reactions: one grid through
 * all categories, each emoji once and in the chosen skin tone. `keepOpen` is
 * true for a pick with Shift held (click or Enter): the caller then leaves
 * the picker open for the next one. The server's own emoji come first and
 * are picked as their token `<:name:id>`. The picker counts no use itself;
 * the caller knows whether a pick inserts, adds a reaction or takes one back.
 * With `marked` a cell also says whether its emoji is picked already, such as
 * the viewer's reactions.
 */
export default function EmojiPicker({
  onSelect,
  marked,
}: {
  onSelect: (emoji: string, keepOpen: boolean) => void;
  marked?: ReadonlySet<string>;
}) {
  const t = useT(catalog);
  // English names once they are loaded; German until then.
  const names = useEmojiNames(useCurrentLocale());
  const entries = useMemo(() => inLanguage(names), [names]);
  const tone = useEmojiTone((state) => state.tone);
  const serverEmoji = useServerEmoji();
  const [query, setQuery] = useState("");
  // Taken once when the picker opens: with Shift it stays open, and a
  // section that reordered under the pointer would send the next click to
  // another emoji.
  const [ranked] = useState(() =>
    rankEmoji(useEmojiUsage.getState().usage, "all", FREQUENT_MAX, Date.now()),
  );
  // The cell that is in the tab order (roving tabindex), counted across the
  // sections.
  const [active, setActive] = useState(0);
  const searchRef = useRef<HTMLInputElement>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  // Emoji newer than this device's emoji font would show as empty boxes.
  const missing = useMissingEmoji(allEmoji, version);

  const browsed = useMemo((): Section[] => {
    // As they were used, in their own tone. Only emoji the data knows and
    // this device draws: a history from older data or another emoji font
    // must not leave an empty box.
    const byEmoji = new Map(
      entries
        .flatMap((entry) => [entry, ...variantsOf(entry)])
        .map((glyph) => [glyph.emoji, glyph]),
    );
    const frequent = ranked.flatMap((emoji) => {
      const glyph = byEmoji.get(emoji);
      return glyph && !missing.has(emoji) ? [glyph] : [];
    });
    return [
      {
        id: SERVER,
        title: t("picker.server"),
        cells: serverEmoji.map(ownCell),
      },
      { id: FREQUENT, title: t("picker.frequent"), cells: frequent },
      ...groups.map((group) => ({
        id: group,
        title: names?.groups[group] ?? group,
        cells: entries
          .filter((entry) => entry.group === group && !missing.has(entry.emoji))
          .map((entry) => skinIn(entry.skins, tone, missing) ?? entry),
      })),
    ].filter((section) => section.cells.length > 0);
  }, [serverEmoji, entries, names, ranked, tone, missing, t]);
  const searching = query.trim() !== "";
  const sections = useMemo(
    (): Section[] =>
      searching
        ? [
            {
              id: "found",
              title: null,
              cells: [
                ...searchServerEmoji(serverEmoji, query).map(ownCell),
                ...findGlyphs(entries, query, tone, missing),
              ],
            },
          ]
        : browsed,
    [searching, serverEmoji, entries, query, tone, missing, browsed],
  );
  const cells = useMemo(
    () => sections.flatMap((section) => section.cells),
    [sections],
  );
  const current = Math.min(active, Math.max(0, cells.length - 1));

  const [cols, setCols] = useState(8);
  useLayoutEffect(() => {
    const grid = scrollRef.current;
    if (!grid) return;
    const measure = () => {
      if (grid.clientWidth > 0)
        setCols(Math.max(5, Math.floor(grid.clientWidth / CELL_WIDTH)));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(grid);
    return () => observer.disconnect();
  }, []);
  const rows = useMemo(
    () =>
      gridRows(
        sections.map(({ title, cells }) => ({
          heading: title !== null,
          size: cells.length,
        })),
        cols,
      ),
    [sections, cols],
  );
  const currentRow = rowOfCell(rows, current);
  // eslint-disable-next-line react-hooks/incompatible-library
  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: (index) =>
      rows[index].kind === "heading" ? HEADING_HEIGHT : ROW_HEIGHT,
    // Another function for other rows: their heights are taken anew.
    getItemKey: useCallback(
      (index: number) => {
        const row = rows[index];
        return row.kind === "heading" ? `h${row.section}` : row.first;
      },
      [rows],
    ),
    overscan: 4,
    // The row in the tab order stays, so scrolling never drops the focus.
    rangeExtractor: (range) => {
      const shown = defaultRangeExtractor(range);
      if (currentRow < 0 || shown.includes(currentRow)) return shown;
      return [...shown, currentRow].sort((a, b) => a - b);
    },
    // The first rows render before the grid is measured.
    initialRect: { width: 0, height: 400 },
  });

  // Another search starts at its first match.
  useLayoutEffect(() => {
    if (scrollRef.current) scrollRef.current.scrollTop = 0;
  }, [query]);

  // The category at the top edge; at the end the last one, which may be too
  // short to get there.
  const top = virtualizer.scrollOffset ?? 0;
  const end = top + (virtualizer.scrollRect?.height ?? 0);
  const topRow =
    end >= virtualizer.getTotalSize() - 1
      ? rows.length - 1
      : virtualizer.getVirtualItemForOffset(top + 1)?.index;
  const inView =
    searching || topRow === undefined
      ? undefined
      : sections[rows[topRow]?.section]?.id;

  const openSection = (index: number) => {
    const before = browsed.slice(0, index);
    flushSync(() => {
      setQuery("");
      setActive(before.reduce((sum, { cells }) => sum + cells.length, 0));
    });
    // In the rows without a search: a heading and the cells per section.
    const row = before.reduce(
      (sum, { cells }) => sum + 1 + Math.ceil(cells.length / cols),
      0,
    );
    virtualizer.scrollToIndex(row, { align: "start" });
  };
  const focusCell = (index: number) => {
    // Rendered first, where it was out of view.
    flushSync(() => setActive(index));
    const row = rowOfCell(rows, index);
    // A section's first row brings its heading along, except on the way
    // down, where the heading comes first.
    const heading = row <= currentRow && rows[row - 1]?.kind === "heading";
    virtualizer.scrollToIndex(heading ? row - 1 : row);
    scrollRef.current
      ?.querySelector<HTMLElement>(`[data-cell="${index}"]`)
      ?.focus({ preventScroll: true });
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
    const next = gridStep(event.key, index, rows);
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

  const cell = (index: number) => {
    const { emoji, label, picture } = cells[index];
    return (
      <button
        key={index}
        type="button"
        title={label}
        aria-label={label}
        aria-pressed={marked?.has(emoji)}
        data-cell={index}
        tabIndex={index === current ? 0 : -1}
        onClick={(event) => {
          setActive(index);
          onSelect(emoji, event.shiftKey);
        }}
        className="lr-emoji-cell"
      >
        {picture ? (
          <img src={picture} alt="" draggable={false} loading="lazy" />
        ) : (
          <span aria-hidden="true">{emoji}</span>
        )}
      </button>
    );
  };
  const items = virtualizer.getVirtualItems();
  // On a touch screen the keyboard would cover the grid: the focus starts on
  // the picker, not in the search field.
  const touch = useMediaQuery("(pointer: coarse)");
  return (
    <div
      className="lr-emoji-picker"
      tabIndex={-1}
      ref={dialogFocusWhen(touch).ref}
    >
      <div className="lr-emoji-head">
        <label className="lr-emoji-search">
          <SearchIcon size={16} />
          <Input
            bare
            type="search"
            aria-label={t("picker.search")}
            placeholder={t("picker.searchShort")}
            value={query}
            ref={searchRef}
            onChange={(event) => {
              setQuery(event.target.value);
              setActive(0);
            }}
            onKeyDown={onSearchKey}
            autoFocus={!touch}
          />
        </label>
        <nav className="lr-emoji-groups" aria-label={t("picker.groups")}>
          {browsed.map((section, index) => {
            const Icon = ICONS[section.id];
            return (
              <button
                key={section.id}
                type="button"
                aria-label={section.title ?? undefined}
                title={section.title ?? undefined}
                aria-current={section.id === inView || undefined}
                onClick={() => openSection(index)}
              >
                <Icon size={18} />
              </button>
            );
          })}
        </nav>
        <EmojiToneButton />
      </div>
      <p
        role="status"
        className={cells.length === 0 ? "lr-emoji-none" : "sr-only"}
      >
        {searching ? t("picker.found", { count: cells.length }) : null}
      </p>
      <div
        ref={scrollRef}
        role="group"
        aria-label={t("picker.gridLabel")}
        className="lr-emoji-grid"
        onKeyDown={onGridKey}
      >
        <div style={{ height: virtualizer.getTotalSize() }}>
          {sections.map(({ id, title }, section) => {
            const shown = items.filter(
              (item) => rows[item.index]?.section === section,
            );
            if (shown.length === 0) return null;
            const { start } = shown[0];
            return (
              <div
                key={id}
                role={title === null ? undefined : "group"}
                aria-label={title ?? undefined}
                className="lr-emoji-section"
                style={{
                  top: start,
                  height: shown[shown.length - 1].end - start,
                }}
              >
                {shown.map((item) => {
                  const row = rows[item.index];
                  const style = { translate: `0 ${item.start - start}px` };
                  return row.kind === "heading" ? (
                    <h3
                      key={item.key}
                      className="lr-emoji-heading"
                      style={style}
                    >
                      {title}
                    </h3>
                  ) : (
                    <div
                      key={item.key}
                      className="lr-emoji-row"
                      style={{
                        ...style,
                        gridTemplateColumns: `repeat(${cols}, minmax(0, 1fr))`,
                      }}
                    >
                      {Array.from({ length: row.length }, (_, n) =>
                        cell(row.first + n),
                      )}
                    </div>
                  );
                })}
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
