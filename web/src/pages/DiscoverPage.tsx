// "Entdecken": the servers their owners put in the directory, with a search
// and filters by language and topic (reference docs/design/v0.10/directory.png).

import {
  Link,
  useNavigate,
  useRouterState,
  useSearch,
} from "@tanstack/react-router";
import { useEffect, useId, useRef, useState, type CSSProperties } from "react";

import { RequestJoinDialog } from "../components/DirectoryDialogs.tsx";
import { MoreIcon, SearchIcon } from "../components/Icons.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { RowMenu } from "../components/RowMenu.tsx";
import type { MenuEntry } from "../components/rowMenuEntries.ts";
import { ServerIconFace } from "../components/ServerIcon.tsx";
import { UserPanel } from "../components/UserPanel.tsx";
import { tileInitials, tileTint } from "../components/initials.ts";
import { notifyError } from "../components/toasts.ts";
import { useDebouncedValue } from "../components/useDebouncedValue.ts";
import { Button } from "../components/ui/Button.tsx";
import { buttonClass } from "../components/ui/buttonClass.ts";
import { IconButton } from "../components/ui/IconButton.tsx";
import { useTooltip } from "../components/ui/Tooltip.tsx";
import { Input } from "../components/ui/Input.tsx";
import { SkeletonRows } from "../components/ui/Skeleton.tsx";
import {
  useDirectoryStatus,
  useJoinListing,
  useListings,
  useWithdrawRequest,
} from "../discover/queries.ts";
import {
  QUERY_MAX,
  SEARCH_DEBOUNCE_MS,
  listingAction,
  listingMenuActions,
  validateQuery,
} from "../discover/rules.ts";
import type { DiscoverSearch } from "../discover/search.ts";
import { TOPICS, topicName } from "../discover/topics.ts";
import type { DirectoryLanguage, Listing } from "../discover/types.ts";
import { useT } from "../i18n/catalog.ts";
import { discovery } from "../i18n/catalogs/discovery.ts";
import { formatDate } from "../i18n/format.ts";
import { OWN_REQUESTS_PATH } from "../messages/notify.ts";
import { openReport } from "../reports/reportTarget.ts";
import { NotFoundCard } from "./NotFoundPage.tsx";
import "./settings.css";
import "./discover.css";

/** The workspace sidebar on `/discover`: the language and topic filters. */
export function DiscoverSidebar() {
  const t = useT(discovery);
  const navigate = useNavigate();
  const { lang, topic } = useSearch({ strict: false }) as DiscoverSearch;
  // Beside one's own requests none is chosen; each leads to the list.
  const listing = useRouterState({
    select: (state) => state.location.pathname === "/discover",
  });
  const { data: status } = useDirectoryStatus();
  const pick = (filter: Pick<DiscoverSearch, "lang" | "topic">) =>
    void navigate({
      to: "/discover",
      search: (previous: DiscoverSearch) => ({ ...previous, ...filter }),
      replace: true,
    });
  const languages = (status?.languages ?? [])
    .filter((language) => language.listings > 0)
    .map(({ code, name }) => ({ value: code, label: name, lang: code }));
  // A topic only leads somewhere with listings on it, like a language.
  const topics = TOPICS.filter((key) =>
    status?.topics.some((entry) => entry.key === key && entry.listings > 0),
  ).map((key) => ({ value: key, label: topicName(key) }));
  return (
    <aside
      className="channel-sidebar settings-sidebar"
      aria-label={t("sidebar.label")}
    >
      <div className="sidebar-brand">{t("page.title")}</div>
      <div className="settings-sidebar-scroll">
        <div className="settings-nav">
          <FilterGroup
            heading={t("sidebar.language")}
            options={languages}
            chosen={listing ? lang : null}
            onPick={(code) => pick({ lang: code })}
          />
          <FilterGroup
            heading={t("sidebar.topic")}
            options={topics}
            chosen={listing ? topic : null}
            onPick={(key) => pick({ topic: key })}
          />
        </div>
      </div>
      <UserPanel />
    </aside>
  );
}

/** One filter of the sidebar: "Alle", then its options, one at a time. */
function FilterGroup<Value extends string>({
  heading,
  options,
  chosen,
  onPick,
}: {
  heading: string;
  /** `lang`: the label's own language, for its pronunciation. */
  options: readonly { value: Value; label: string; lang?: string }[];
  /** `undefined` for "Alle", `null` for none, not even that. */
  chosen: Value | undefined | null;
  onPick: (value: Value | undefined) => void;
}) {
  const t = useT(discovery);
  const headingId = useId();
  return (
    <div className="settings-nav-group">
      <h2 className="settings-nav-heading" id={headingId}>
        {heading}
      </h2>
      <ul aria-labelledby={headingId}>
        <li>
          <FilterButton
            label={t("sidebar.all")}
            pressed={chosen === undefined}
            onClick={() => onPick(undefined)}
          />
        </li>
        {options.map(({ value, label, lang }) => (
          <li key={value}>
            <FilterButton
              label={label}
              lang={lang}
              pressed={chosen === value}
              onClick={() => onPick(value)}
            />
          </li>
        ))}
      </ul>
    </div>
  );
}

function FilterButton({
  label,
  lang,
  pressed,
  onClick,
}: {
  label: string;
  lang?: string;
  pressed: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      className="settings-nav-link discover-filter"
      aria-pressed={pressed}
      lang={lang}
      onClick={onClick}
    >
      {label}
    </button>
  );
}

export function DiscoverPage({ q, lang, topic }: DiscoverSearch) {
  const t = useT(discovery);
  const navigate = useNavigate();
  const [input, setInput] = useState(q ?? "");
  const typed = useDebouncedValue(input.trim(), SEARCH_DEBOUNCE_MS);
  // A search the page did not write (the rail's tile, back) replaces the
  // field, so the effect below does not write the old one back.
  const [seen, setSeen] = useState(q ?? "");
  if ((q ?? "") !== seen) {
    setSeen(q ?? "");
    if ((q ?? "") !== typed && (q ?? "") !== input.trim()) setInput(q ?? "");
  }
  // The search reaches the address once typing pauses; the list follows it.
  useEffect(() => {
    if (typed !== input.trim()) return;
    if (typed === (q ?? "") || validateQuery(typed)) return;
    void navigate({
      to: "/discover",
      search: (previous: DiscoverSearch) => ({
        ...previous,
        q: typed || undefined,
      }),
      replace: true,
    });
  }, [typed, input, q, navigate]);
  const { data: status } = useDirectoryStatus();
  // Switched off while open: the page is gone, as on a fresh visit.
  const off = status?.enabled === false;
  const listings = useListings(q ?? "", lang, topic, !off);
  const [requesting, setRequesting] = useState<Listing | null>(null);
  const rows = listings.data?.pages.flatMap((page) => page.listings);

  if (off)
    return (
      <div className="px-6 py-10">
        <NotFoundCard />
      </div>
    );

  return (
    <div className="discover-screen">
      {/* The shell's header line, empty here as in the reference. */}
      <div className="page-header-line" aria-hidden="true" />
      <div className="discover-scroll">
        <section className="discover-page" aria-labelledby="discover-title">
          <header className="discover-page-head">
            <h1 id="discover-title">{t("page.title")}</h1>
            <p>{t("page.lead")}</p>
          </header>
          <div className="discover-tools">
            <div className="discover-search">
              <SearchIcon size={16} aria-hidden="true" />
              <Input
                type="search"
                aria-label={t("page.search")}
                placeholder={t("page.search")}
                maxLength={QUERY_MAX}
                value={input}
                onChange={(event) => setInput(event.target.value)}
              />
            </div>
            <Link to={OWN_REQUESTS_PATH} className={buttonClass()}>
              {t("own.title")}
            </Link>
          </div>
          {listings.isError && !rows ? (
            <LoadError
              message={t("page.loadFailed")}
              pending={listings.isFetching}
              onRetry={() => void listings.refetch()}
            />
          ) : !rows ? (
            <SkeletonRows count={4} className="discover-skeleton" />
          ) : rows.length === 0 ? (
            <p className="discover-empty">{t("page.empty")}</p>
          ) : (
            <>
              <ul className="discover-list" aria-label={t("page.listLabel")}>
                {rows.map((listing) => (
                  <DiscoverRow
                    key={listing.server_id}
                    listing={listing}
                    languages={status?.languages ?? []}
                    onRequest={setRequesting}
                    onReport={(reported) =>
                      openReport({
                        kind: "server",
                        id: reported.server_id,
                        name: reported.name,
                      })
                    }
                  />
                ))}
              </ul>
              {listings.isError ? (
                <div className="discover-more">
                  <LoadError
                    message={t("page.loadFailed")}
                    pending={listings.isFetching}
                    onRetry={() =>
                      void (listings.isFetchNextPageError
                        ? listings.fetchNextPage()
                        : listings.refetch())
                    }
                  />
                </div>
              ) : listings.hasNextPage && !listings.isPlaceholderData ? (
                // While a new search loads, the rows and their next page
                // are the previous search's (keepPreviousData).
                <div className="discover-more">
                  <Button
                    pending={listings.isFetchingNextPage}
                    pendingLabel={t("page.more")}
                    onClick={() => void listings.fetchNextPage()}
                  >
                    {t("page.more")}
                  </Button>
                </div>
              ) : null}
            </>
          )}
        </section>
      </div>
      <RequestJoinDialog
        listing={requesting}
        onClose={() => setRequesting(null)}
      />
    </div>
  );
}

export function DiscoverRow({
  listing,
  languages,
  onRequest,
  onReport,
  onLeave,
}: {
  listing: Listing;
  languages: readonly DirectoryLanguage[];
  onRequest: (listing: Listing) => void;
  /** Opens "Server melden"; without it the row has no "…" menu. */
  onReport?: (listing: Listing) => void;
  /** The button led to the server: a dialog showing the row closes. */
  onLeave?: () => void;
}) {
  const t = useT(discovery);
  const nameId = useId();
  const language =
    languages.find((entry) => entry.code === listing.language)?.name ??
    listing.language;
  const members = t("row.members", { count: listing.member_count });
  return (
    <li className="discover-row">
      <span
        aria-hidden="true"
        className="discover-tile"
        style={
          { "--server-tile": tileTint(listing.server_id) } as CSSProperties
        }
      >
        <ServerIconFace
          url={listing.icon_url}
          fallback={tileInitials(listing.name)}
        />
      </span>
      <div className="discover-row-text">
        <h2 id={nameId}>{listing.name}</h2>
        <p className="discover-row-description">{listing.description}</p>
        <p className="discover-row-meta">
          {/* The settings preview lacks both until they are chosen. */}
          {[language, topicName(listing.topic), members]
            .filter(Boolean)
            .join(" · ")}
        </p>
      </div>
      <ListingButton
        listing={listing}
        describedBy={nameId}
        onRequest={() => onRequest(listing)}
        onLeave={onLeave}
      />
      {onReport ? (
        <ListingMenu listing={listing} onReport={() => onReport(listing)} />
      ) : null}
    </li>
  );
}

/** The row's "…": "Melden", and "Anfrage zurückziehen" while one waits. */
function ListingMenu({
  listing,
  onReport,
}: {
  listing: Listing;
  onReport: () => void;
}) {
  const t = useT(discovery);
  const button = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const withdraw = useWithdrawRequest();
  const label = t("actions.more", { name: listing.name });
  const entries = listingMenuActions(listing).map((action): MenuEntry =>
    action === "report"
      ? { kind: "item", label: t("actions.report"), onSelect: onReport }
      : {
          kind: "item",
          label: t("actions.withdraw"),
          // One withdrawal at a time; a second would find nothing to take.
          disabled: withdraw.isPending,
          onSelect: () =>
            withdraw.mutate(listing.server_id, {
              onError: (error) => notifyError(error),
            }),
        },
  );
  return (
    <>
      <IconButton
        ref={button}
        label={label}
        icon={<MoreIcon size={18} />}
        size="sm"
        className="discover-more-button"
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen((value) => !value)}
      />
      {open ? (
        <RowMenu
          open
          onClose={() => setOpen(false)}
          anchor={button}
          label={label}
          entries={entries}
        />
      ) : null}
    </>
  );
}

function ListingButton({
  listing,
  describedBy,
  onRequest,
  onLeave,
}: {
  listing: Listing;
  /** The row's name, so "Beitreten" says which server. */
  describedBy: string;
  onRequest: () => void;
  onLeave: (() => void) | undefined;
}) {
  const t = useT(discovery);
  const navigate = useNavigate();
  const join = useJoinListing();
  switch (listingAction(listing)) {
    case "open":
      return (
        <Link
          to="/s/$serverId"
          params={{ serverId: listing.server_id }}
          aria-describedby={describedBy}
          className={buttonClass({ className: "discover-action" })}
          onClick={onLeave}
        >
          {t("actions.open")}
        </Link>
      );
    case "join":
      return (
        <Button
          variant="primary"
          className="discover-action"
          aria-describedby={describedBy}
          pending={join.isPending}
          pendingLabel={t("actions.joining")}
          onClick={() =>
            join.mutate(listing.server_id, {
              onSuccess: (server) => {
                onLeave?.();
                void navigate({
                  to: "/s/$serverId",
                  params: { serverId: server.id },
                });
              },
              onError: (error) => notifyError(error),
            })
          }
        >
          {t("actions.join")}
        </Button>
      );
    case "request":
      return (
        <Button
          className="discover-action"
          aria-describedby={describedBy}
          onClick={onRequest}
        >
          {t("actions.request")}
        </Button>
      );
    case "requested":
      return (
        <Button
          className="discover-action"
          aria-describedby={describedBy}
          disabled
        >
          {t("actions.requested")}
        </Button>
      );
    case "declined":
      return (
        <DeclinedButton describedBy={describedBy} retryAt={listing.retry_at} />
      );
  }
}

/**
 * "Nicht angenommen": unavailable, yet focusable, so its tooltip can say
 * from when the person may ask again, on hover and on keyboard focus. A
 * disabled button gets neither, and a `title` shows on hover only.
 */
function DeclinedButton({
  describedBy,
  retryAt,
}: {
  describedBy: string;
  retryAt: string | null;
}) {
  const t = useT(discovery);
  const until = retryAt
    ? t("actions.declinedUntil", { date: formatDate(retryAt) })
    : null;
  const tip = useTooltip({ label: t("actions.declined"), detail: until });
  return (
    <>
      <Button
        {...(until ? tip.trigger : {})}
        className="discover-action"
        aria-disabled="true"
        aria-describedby={
          until ? `${describedBy} ${describedBy}-until` : describedBy
        }
      >
        {t("actions.declined")}
      </Button>
      {/* The tooltip is hidden from screen readers; this is not. */}
      {until ? (
        <span id={`${describedBy}-until`} className="sr-only">
          {until}
        </span>
      ) : null}
      {until ? tip.tooltip : null}
    </>
  );
}
