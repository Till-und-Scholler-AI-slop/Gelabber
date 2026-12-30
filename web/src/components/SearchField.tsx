// The header's search field (#377) with what it suggests for the filter
// being typed (GEL-141): the filters themselves, people, kinds of content
// and a day.
import {
  useId,
  useState,
  type KeyboardEvent,
  type ReactNode,
  type RefObject,
} from "react";

import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { formatDate } from "../i18n/format.ts";
import { useLocalDay } from "../lib/localDay.ts";
import type { MentionMember } from "../messages/mentions.ts";
import {
  askedAt,
  DATE_KEYS,
  dayStart,
  FILTER_KEYS,
  HAS,
  isDateKey,
  localDayOf,
  peopleFor,
  personValue,
  pickAt,
  splitMarks,
  type DateKey,
  type Filter,
} from "../messages/searchFilters.ts";
import { Avatar } from "./Avatar.tsx";
import { CloseIcon, SearchIcon } from "./Icons.tsx";
import { Button } from "./ui/Button.tsx";
import { Strip } from "./ui/Strip.tsx";
import { FieldShell } from "./ui/FieldShell.tsx";
import { Input } from "./ui/Input.tsx";

type Option = { key: string; row: ReactNode; text: () => string };

export function SearchField({
  field,
  value,
  onChange,
  onEnter,
  people,
  label,
  onLeaveEmpty,
}: {
  field: RefObject<HTMLInputElement | null>;
  value: string;
  onChange: (text: string) => void;
  /** Enter, unless it took a suggestion or ended a composition. */
  onEnter: () => void;
  /** Whom `from:` and `mentions:` can name. */
  people: readonly MentionMember[];
  label: string;
  /** The empty field lost the focus. */
  onLeaveEmpty: () => void;
}) {
  const t = useT(chat);
  const listId = useId();
  const [focused, setFocused] = useState(false);
  // For the text it was read in: any other was not typed, and the caret is
  // at its end.
  const [caret, setCaret] = useState({ text: "", at: 0 });
  const [active, setActive] = useState<number | null>(null);
  const [dismissed, setDismissed] = useState<string | null>(null);
  // The filters that stand are marks; the input holds what is typed after.
  const { marks, head, rest } = splitMarks(value, people);
  const at = caret.text === value ? caret.at : value.length;
  const asked =
    focused && value && dismissed !== value ? askedAt(value, at, people) : null;

  /** A filter as its mark says it: "Von Anna", "Enthält Bild". */
  const markName = (filter: Filter): string => {
    const value =
      "person" in filter
        ? filter.person.name
        : "has" in filter
          ? t(`search.has.${filter.has}`)
          : formatDate(dayStart(filter.day), { dateStyle: "medium" });
    return `${t(`search.filter.${filter.key}`)} ${value}`;
  };

  const options = ((): Option[] => {
    if (!asked) return [];
    if (asked.for === "key")
      return FILTER_KEYS.filter(
        (key) =>
          key.startsWith(asked.word) ||
          t(`search.filter.${key}`).toLowerCase().startsWith(asked.word),
      ).map((key) => ({
        key,
        row: (
          <>
            <span>{t(`search.filter.${key}`)}</span>
            <small>{key}:</small>
          </>
        ),
        text: () => pickAt(value, at, key, ""),
      }));
    const { key, value: typed } = asked;
    if (key === "has")
      return HAS.filter(
        (has) =>
          has.startsWith(typed.toLowerCase()) ||
          t(`search.has.${has}`).toLowerCase().startsWith(typed.toLowerCase()),
      ).map((has) => ({
        key: has,
        row: (
          <>
            <span>{t(`search.has.${has}`)}</span>
            <small>{has}</small>
          </>
        ),
        text: () => pickAt(value, at, key, has),
      }));
    if (isDateKey(key)) return [];
    return peopleFor(typed, people).map((person) => ({
      key: person.id,
      row: (
        <>
          <Avatar
            id={person.id}
            name={person.name}
            url={person.avatar_url ?? null}
            decorative
          />
          <span>{person.name}</span>
          {person.username ? <small>@{person.username}</small> : null}
        </>
      ),
      text: () => pickAt(value, at, key, personValue(person, people)),
    }));
  })();
  const asksValue = asked?.for === "value" ? asked : null;
  const settled = asksValue?.done === true && options.length <= 1;
  const date =
    asksValue && isDateKey(asksValue.key) && !settled ? asksValue.key : null;
  const open = options.length > 0 && !settled;
  // A value is wanted: its first suggestion is the answer to Enter. A word
  // only may become a filter, so nothing is until an arrow key asks.
  const current = Math.min(active ?? (asksValue ? 0 : -1), options.length - 1);

  const track = (input: HTMLInputElement) => {
    setCaret({
      text: head + input.value,
      at: head.length + (input.selectionStart ?? 0),
    });
    setActive(null);
  };
  const take = (text: string) => {
    onChange(text);
    setActive(null);
    field.current?.focus();
  };

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.nativeEvent.isComposing) return;
    if (open && (event.key === "ArrowDown" || event.key === "ArrowUp")) {
      event.preventDefault();
      const down = event.key === "ArrowDown";
      const next = current < 0 && !down ? -1 : current + (down ? 1 : -1);
      setActive((next + options.length) % options.length);
      return;
    }
    const option = open ? options[current] : undefined;
    if (
      option &&
      (event.key === "Enter" || (event.key === "Tab" && !event.shiftKey))
    ) {
      event.preventDefault();
      take(option.text());
      return;
    }
    if (
      event.key === "Backspace" &&
      marks.length > 0 &&
      event.currentTarget.selectionEnd === 0
    ) {
      event.preventDefault();
      dropMark(marks.length - 1);
      return;
    }
    if (event.key === "ArrowDown" && !open) {
      const hit = event.currentTarget
        .closest(".lr-look-up")
        ?.querySelector<HTMLElement>(".lr-small-row__open");
      if (hit) {
        event.preventDefault();
        hit.focus();
      }
      return;
    }
    if (event.key === "Enter") onEnter();
    // With nothing in the field Esc closes the look-up.
    if (event.key !== "Escape" || !value) return;
    event.preventDefault();
    if (asksValue && (open || date)) setDismissed(value);
    else onChange("");
  };
  const dropMark = (index: number) => {
    onChange(
      marks
        .filter((_, other) => other !== index)
        .map((mark) => `${mark.text} `)
        .join("") + rest,
    );
    field.current?.focus();
  };

  return (
    <FieldShell
      className="lr-header-search"
      data-active={value ? "" : undefined}
      onClick={(event) => {
        // The whole frame is the field: on a phone it is an icon.
        if (!(event.target as Element).closest(".lr-search-suggestions"))
          field.current?.focus();
      }}
      onFocus={() => setFocused(true)}
      onBlur={(event) => {
        if (event.currentTarget.contains(event.relatedTarget)) return;
        setFocused(false);
        setDismissed(null);
      }}
    >
      <SearchIcon size={16} />
      {marks.map(({ filter, text }, index) => {
        const name = markName(filter);
        return (
          <span key={text} className="lr-search-mark-filter">
            <span>{name}</span>
            <button
              type="button"
              aria-label={t("search.filter.remove", { filter: name })}
              onClick={() => dropMark(index)}
            >
              <CloseIcon size={12} />
            </button>
          </span>
        );
      })}
      <Input
        bare
        ref={field}
        type="search"
        autoComplete="off"
        value={rest}
        maxLength={200}
        onChange={(event) => {
          track(event.target);
          onChange(head + event.target.value);
        }}
        onSelect={(event) => {
          if (head.length + (event.currentTarget.selectionStart ?? 0) !== at)
            track(event.currentTarget);
        }}
        onBlur={onLeaveEmpty}
        onKeyDown={onKeyDown}
        placeholder={t("pane.searchPlaceholder")}
        aria-label={label}
        aria-autocomplete="list"
        aria-controls={open ? listId : undefined}
        aria-activedescendant={
          open && current >= 0 ? `${listId}-${current}` : undefined
        }
        aria-keyshortcuts="Control+F Meta+F Control+Shift+F Meta+Shift+F"
      />
      {value ? (
        <button
          type="button"
          className="lr-search-clear"
          aria-label={t("search.clear")}
          onClick={() => {
            onChange("");
            field.current?.focus();
          }}
        >
          <CloseIcon size={14} />
        </button>
      ) : null}
      {open ? (
        <ul
          id={listId}
          role="listbox"
          className="ui-float lr-mention-list lr-search-suggestions"
          aria-label={t("search.suggestions")}
        >
          {options.map((option, index) => (
            <li
              key={option.key}
              id={`${listId}-${index}`}
              role="option"
              aria-selected={index === current}
              className={index === current ? "is-active" : undefined}
              // Before the field's blur, which would close the list.
              onPointerDown={(event) => {
                event.preventDefault();
                take(option.text());
              }}
              onPointerMove={() => setActive(index)}
            >
              {option.row}
            </li>
          ))}
        </ul>
      ) : date ? (
        <DayPicker
          kind={date}
          onKind={(kind) => take(pickAt(value, at, kind, ""))}
          onDay={(day) => take(pickAt(value, at, date, day))}
          onEscape={() => {
            field.current?.focus();
            setDismissed(value);
          }}
        />
      ) : asksValue && !asksValue.done && asksValue.key !== "has" ? (
        <p
          role="status"
          className="ui-float lr-mention-note lr-search-suggestions"
        >
          {t("search.noPeople")}
        </p>
      ) : null}
    </FieldShell>
  );
}

/** Before, on or after a day, for a date filter. */
function DayPicker({
  kind,
  onKind,
  onDay,
  onEscape,
}: {
  kind: DateKey;
  onKind: (kind: DateKey) => void;
  onDay: (day: string) => void;
  onEscape: () => void;
}) {
  const t = useT(chat);
  useLocalDay();
  const today = localDayOf(new Date());
  return (
    <div
      className="ui-float lr-search-suggestions lr-search-day"
      onKeyDown={(event) => {
        if (event.key !== "Escape") return;
        event.preventDefault();
        onEscape();
      }}
    >
      <Strip
        label={t("search.dateKind")}
        options={DATE_KEYS.map((key) => ({
          value: key,
          label: t(`search.filter.${key}`),
        }))}
        value={kind}
        onChange={onKind}
      />
      <Input
        type="date"
        aria-label={t("search.day")}
        onKeyDown={(event) => {
          if (event.key === "Enter" && event.currentTarget.value)
            onDay(event.currentTarget.value);
        }}
        // Typing a year passes through years that are none.
        onBlur={(event) => {
          if (event.currentTarget.value) onDay(event.currentTarget.value);
        }}
      />
      <div>
        <Button size="sm" variant="ghost" onClick={() => onDay(today)}>
          {t("day.today")}
        </Button>
        <Button
          size="sm"
          variant="ghost"
          onClick={() => onDay(localDayOf(dayStart(today, -1)))}
        >
          {t("day.yesterday")}
        </Button>
      </div>
    </div>
  );
}
