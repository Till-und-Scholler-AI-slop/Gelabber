// The row above the hits (GEL-141): what the search filters by, and a click
// to set, change or drop it. It reads and writes the field's text.
import { CloseIcon } from "../components/Icons.tsx";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { formatDate } from "../i18n/format.ts";
import type { MentionMember } from "./mentions.ts";
import {
  DATE_KEYS,
  dayStart,
  dropFilters,
  filtersIn,
  putFilter,
  type FilterKey,
} from "./searchFilters.ts";

type Chip = {
  name: "from" | "mentions" | "has" | "date";
  keys: readonly FilterKey[];
  /** What a click asks for in the field. */
  asks: FilterKey;
  value: string;
};

export function SearchFilterRow({
  text,
  onText,
  people,
}: {
  text: string;
  /** Writes the field and puts the caret at its end. */
  onText: (text: string) => void;
  people: readonly MentionMember[];
}) {
  const t = useT(chat);
  const filters = filtersIn(text, people);
  const person = (key: "from" | "mentions") =>
    filters
      .flatMap((filter) => (filter.key === key ? filter.person.name : ""))
      .findLast(Boolean) ?? "";
  const dates = filters.filter((filter) => "day" in filter);
  const chips: Chip[] = [
    { name: "from", keys: ["from"], asks: "from", value: person("from") },
    {
      name: "mentions",
      keys: ["mentions"],
      asks: "mentions",
      value: person("mentions"),
    },
    {
      name: "has",
      keys: ["has"],
      asks: "has",
      value: filters
        .flatMap((filter) =>
          filter.key === "has" ? t(`search.has.${filter.has}`) : [],
        )
        .join(", "),
    },
    {
      name: "date",
      keys: DATE_KEYS,
      // The other end of a range, once it has one.
      asks: dates.some(({ key }) => key === "after")
        ? "before"
        : dates.some(({ key }) => key === "before")
          ? "after"
          : "during",
      value: dates
        .map(
          (filter) =>
            `${t(`search.filter.${filter.key}`)} ${formatDate(dayStart(filter.day), { dateStyle: "medium" })}`,
        )
        .join(", "),
    },
  ];
  return (
    <div
      role="group"
      aria-label={t("search.filters")}
      className="lr-search-filters"
    >
      {chips.map(({ name, keys, asks, value }) => {
        const label = t(`search.filter.${name}`);
        return (
          <span key={name} data-set={value ? "" : undefined}>
            <button
              type="button"
              onClick={() => onText(putFilter(text, asks, ""))}
            >
              {value ? `${label}: ${value}` : label}
            </button>
            {value ? (
              <button
                type="button"
                aria-label={t("search.filter.remove", { filter: label })}
                onClick={() => onText(dropFilters(text, keys))}
              >
                <CloseIcon size={12} />
              </button>
            ) : null}
          </span>
        );
      })}
    </div>
  );
}
