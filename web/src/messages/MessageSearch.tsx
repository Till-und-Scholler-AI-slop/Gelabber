import { keepPreviousData, useInfiniteQuery } from "@tanstack/react-query";
import { useMemo, useState, type KeyboardEvent } from "react";
import {
  searchMessages,
  TOTAL_MAX,
  type SearchOrder,
  type SearchScope,
} from "./search.ts";
import {
  dropFilters,
  FILTER_KEYS,
  filtersIn,
  looksFor,
  readSearch,
} from "./searchFilters.ts";
import { searchKey } from "./sideViews.ts";
import { scopeGeneration, useUserId } from "../auth/scope.ts";
import { messagePreview } from "./notify.ts";
import { asGif, type Message } from "./types.ts";
import { MessageContent } from "./MessageContent.tsx";
import { useKnownChannels } from "../servers/knownChannels.ts";
import { readableMentions, type MentionMember } from "./mentions.ts";
import { plainText } from "./markdown.ts";
import { plainLine } from "./system.ts";
import {
  mentionRenderer,
  messagePing,
} from "../components/mentionRenderer.tsx";
import { useMentions } from "../components/mentionContext.ts";
import { useServerEmoji } from "../components/serverEmojiContext.ts";
import { BlockedFold } from "../blocks/BlockedFold.tsx";
import { useBlockedRuns } from "../blocks/useBlockedRuns.ts";
import { SmallRow } from "../components/SmallRow.tsx";
import { Button } from "../components/ui/Button.tsx";
import { SkeletonRows } from "../components/ui/Skeleton.tsx";
import { SmallAttachments } from "../components/Attachments.tsx";
import { GifMessageButton } from "../components/GifPicker.tsx";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { personName } from "../components/personName.ts";
import { PostHits } from "../forums/PostHits.tsx";
import { type PostCard, type PostPlace } from "../forums/types.ts";

/** What a conversation's search covers beyond it (GEL-137). */
export type WideSearch = {
  scope: Exclude<SearchScope, { channelId: string }>;
  /** The other choice: this conversation, by what it is. */
  here?: string;
  /** Who the hits can mention, when not the open conversation's members. */
  members?: readonly MentionMember[];
} & Elsewhere;

/** The hits outside the open conversation. */
export type Elsewhere = {
  /** Names the conversation a hit is in, or the `post` it is in. */
  place: (message: Message, post?: PostPlace) => string;
  /** A hit in a channel or `post` whose content warning the user has not
   * confirmed (GEL-264) shows only where it is. */
  hidden?: (message: Message, post?: PostPlace) => boolean;
  /** Whether a post found by its title is left out for the same reason. */
  postHidden?: (post: PostCard) => boolean;
  /** Opens another conversation at this message. */
  open: (message: Message) => void;
  /** Opens a post whose title matches. */
  openPost?: (post: PostCard) => void;
};

/**
 * The hits for `text` in one conversation, or in all of `wide`, shown where
 * its history was. The text is typed into the header's search field (#377);
 * this lists, and sets the filters in it (GEL-141).
 */
export function MessageSearch({
  channelId,
  forum = false,
  text,
  onText,
  people,
  wide,
  elsewhere = wide,
  searchesWide,
  onScope,
  order,
  fold,
  onJump,
  onClose,
}: {
  channelId: string;
  /** It is a forum: the hits are in its posts. */
  forum?: boolean;
  /** What is searched for: the field's text once typing paused. */
  text: string;
  onText: (text: string) => void;
  /** Whom a filter can name. */
  people: readonly MentionMember[];
  wide?: WideSearch;
  /** A forum's hits are all in its posts, also without `wide`. */
  elsewhere?: Elsewhere;
  /** The search covers `wide`, not this conversation alone. */
  searchesWide: boolean;
  onScope: (wide: boolean) => void;
  order: SearchOrder;
  /** Fold the hits of people the user blocks, as the list does (#565). */
  fold: boolean;
  /** To a hit of the open conversation. */
  onJump: (id: string) => void;
  /** Shows the open conversation: a found post is the open one. */
  onClose: () => void;
}) {
  const t = useT(chat);
  const ts = useT(servers);
  const userId = useUserId();
  const mentionable = useMentions();
  const { roles, me } = mentionable;
  const members = (searchesWide && wide?.members) || mentionable.members;
  const channels = useKnownChannels();
  const serverEmoji = useServerEmoji();
  const generation = scopeGeneration();
  const search = readSearch(text, people);
  const scope: SearchScope =
    searchesWide && wide
      ? wide.scope
      : { in: forum ? "forum" : "channel", channelId };
  const query = useInfiniteQuery({
    queryKey: searchKey({ userId, generation }, scope, search, order),
    // Each page keeps the order it is in: the last hits stay shown while
    // the other order loads.
    queryFn: async ({ pageParam, signal }) => ({
      ...(await searchMessages(scope, search, order, pageParam, signal)),
      order,
    }),
    initialPageParam: undefined as Message | undefined,
    getNextPageParam: (page) =>
      page.has_more
        ? page.messages.at(page.order === "newest" ? 0 : -1)
        : undefined,
    enabled: Boolean(userId) && looksFor(search),
    retry: false,
    staleTime: 0,
    // Typing on keeps the last hits instead of flashing "Suche läuft…".
    placeholderData: keepPreviousData,
  });
  const pages = query.data?.pages;
  const rows = useMemo(
    () =>
      pages?.flatMap(({ messages, order }) =>
        order === "newest" ? messages.toReversed() : messages,
      ) ?? [],
    [pages],
  );
  const runs = useBlockedRuns(rows, fold);
  const [unfolded, setUnfolded] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
  const matched = useMemo(
    () => pages?.flatMap((page) => page.matched) ?? [],
    [pages],
  );
  const newest = pages?.[0];
  const posts = (newest?.posts ?? []).filter(
    (post) => !elsewhere?.postHidden?.(post),
  );
  const total =
    newest?.total === undefined ? undefined : newest.total + posts.length;
  const places = useMemo(
    () => Object.assign({}, ...(pages?.map((page) => page.places) ?? [])),
    [pages],
  ) as Record<string, PostPlace>;
  return (
    <section
      className="lr-search"
      aria-label={t("search.label")}
      onKeyDown={moveBetweenHits}
    >
      <p role="status" className="lr-search-count">
        {total === undefined || total === 0
          ? null
          : t("search.results", {
              count: total,
              n: total > TOTAL_MAX ? `${TOTAL_MAX}+` : String(total),
            })}
      </p>
      <div
        className="lr-search-results"
        aria-live="polite"
        aria-busy={query.isFetching || undefined}
      >
        {query.isPending ? <SkeletonRows count={4} avatars /> : null}
        {query.error ? (
          <div role="alert">
            <p>{t("search.failed")}</p>
            <button
              type="button"
              onClick={() =>
                query.isFetchNextPageError
                  ? void query.fetchNextPage()
                  : void query.refetch()
              }
            >
              {t("list.reload")}
            </button>
          </div>
        ) : null}
        <PostHits
          posts={posts}
          onOpen={
            elsewhere?.openPost &&
            ((post) =>
              // The open one is behind the hits.
              post.id === channelId ? onClose() : elsewhere.openPost?.(post))
          }
        />
        {query.isSuccess && rows.length === 0 && posts.length === 0 ? (
          <div className="lr-search-none">
            <p>{t("search.none")}</p>
            {wide && !searchesWide ? (
              <Button size="sm" onClick={() => onScope(true)}>
                {t(
                  wide.scope.in === "dms"
                    ? "search.everywhereDms"
                    : "search.everywhere",
                )}
              </Button>
            ) : filtersIn(text, people).length > 0 ? (
              <Button
                size="sm"
                onClick={() => onText(dropFilters(text, FILTER_KEYS))}
              >
                {t("search.noFilters")}
              </Button>
            ) : null}
          </div>
        ) : null}
        {rows.map((message, index) => {
          const start = runs?.start[index] ?? -1;
          if (start !== -1 && !unfolded.has(rows[start]!.id))
            return start === index ? (
              <BlockedFold
                key={message.id}
                count={runs?.length.get(index) ?? 1}
                onShow={() =>
                  setUnfolded((current) => new Set(current).add(message.id))
                }
              />
            ) : null;
          const place = elsewhere?.place(message, places[message.channel_id]);
          if (wide?.hidden?.(message, places[message.channel_id]))
            return (
              <SmallRow
                key={message.id}
                author={message.author}
                at={message.created_at}
                place={place}
                label={t("search.hitLabelIn", {
                  name: personName(message.author),
                  place: place ?? "",
                  text: ts("contentNotice.hidden"),
                })}
                onOpen={() => wide.open(message)}
              >
                {ts("contentNotice.hidden")}
              </SmallRow>
            );
          const name = personName(message.author);
          const gif = asGif(message.gif);
          const line =
            plainLine(message) ??
            (readableMentions(
              plainText(message.content),
              members,
              roles,
              channels,
              serverEmoji,
            ) ||
              messagePreview(message, ""));
          return (
            <SmallRow
              key={message.id}
              author={message.author}
              at={message.created_at}
              place={place}
              label={
                place
                  ? t("search.hitLabelIn", { name, place, text: line })
                  : t("search.hitLabel", { name, text: line })
              }
              onOpen={() => {
                if (elsewhere && message.channel_id !== channelId)
                  elsewhere.open(message);
                else onJump(message.id);
              }}
              files={
                message.attachments.length > 0 || gif ? (
                  <div className="lr-search-files">
                    <SmallAttachments attachments={message.attachments} />
                    {gif ? <GifMessageButton gif={gif} /> : null}
                  </div>
                ) : null
              }
            >
              {plainLine(message) ?? (
                <MessageContent
                  content={message.content}
                  renderMention={mentionRenderer(
                    members,
                    roles,
                    me,
                    message.content,
                    messagePing(message),
                  )}
                  interactive={false}
                  highlight={matched}
                />
              )}
            </SmallRow>
          );
        })}
        {query.hasNextPage ? (
          <button
            type="button"
            disabled={query.isFetchingNextPage}
            onClick={() => void query.fetchNextPage()}
            className="lr-button-secondary"
          >
            {t(
              query.isFetchingNextPage
                ? "search.loadingMore"
                : order === "newest"
                  ? "search.older"
                  : "search.newer",
            )}
          </button>
        ) : null}
      </div>
    </section>
  );
}

/** ↑ and ↓ go from hit to hit. */
function moveBetweenHits(event: KeyboardEvent<HTMLElement>) {
  if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
  const hits = [
    ...event.currentTarget.querySelectorAll<HTMLElement>(".lr-small-row__open"),
  ];
  const at = hits.findIndex((hit) => hit === document.activeElement);
  const next = hits[at + (event.key === "ArrowDown" ? 1 : -1)];
  if (at === -1 || !next) return;
  event.preventDefault();
  next.focus();
}
