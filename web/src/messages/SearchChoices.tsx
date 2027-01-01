// The one row under the search field (GEL-141): where it looks, a filter to
// add, and the order. Set filters are marks in the field.
import { MenuChoice, MenuWord } from "../components/MenuChoice.tsx";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import type { MentionMember } from "./mentions.ts";
import type { WideSearch } from "./MessageSearch.tsx";
import type { SearchOrder } from "./search.ts";
import { filtersIn, putFilter, type FilterKey } from "./searchFilters.ts";

export function SearchChoices({
  text,
  onText,
  people,
  wide,
  searchesWide,
  onScope,
  order,
  onOrder,
}: {
  text: string;
  /** Writes the field and puts the caret at its end. */
  onText: (text: string) => void;
  people: readonly MentionMember[];
  wide?: WideSearch;
  searchesWide: boolean;
  onScope: (wide: boolean) => void;
  order: SearchOrder;
  onOrder: (order: SearchOrder) => void;
}) {
  const t = useT(chat);
  const dates = filtersIn(text, people).filter((filter) => "day" in filter);
  // The other end of a range, once it has one.
  const date: FilterKey = dates.some(({ key }) => key === "after")
    ? "before"
    : dates.some(({ key }) => key === "before")
      ? "after"
      : "during";
  const asks = {
    from: "from",
    mentions: "mentions",
    has: "has",
    date,
  } as const;
  return (
    <div className="lr-search-choices">
      {wide ? (
        <MenuChoice
          label={t("search.scope")}
          options={[
            {
              value: "wide",
              label: t(
                wide.scope.in === "dms" ? "search.allDms" : "search.thisServer",
              ),
            },
            {
              value: "conversation",
              label:
                wide.here ??
                t(
                  wide.scope.in === "dms"
                    ? "search.thisConversation"
                    : "search.thisChannel",
                ),
            },
          ]}
          value={searchesWide ? "wide" : "conversation"}
          onChange={(value) => onScope(value === "wide")}
        />
      ) : null}
      <MenuWord
        label={t("search.filter")}
        word={t("search.filter")}
        entries={(["from", "mentions", "has", "date"] as const).map((name) => ({
          kind: "item",
          label: t(`search.filter.${name}`),
          onSelect: () => onText(putFilter(text, asks[name], "")),
        }))}
      />
      <MenuChoice
        label={t("search.order")}
        options={[
          { value: "newest", label: t("search.newest") },
          { value: "oldest", label: t("search.oldest") },
        ]}
        value={order}
        onChange={onOrder}
      />
    </div>
  );
}
