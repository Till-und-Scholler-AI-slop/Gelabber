import { keepPreviousData, useInfiniteQuery } from "@tanstack/react-query";
import {
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  searchMessages,
  TOTAL_MAX,
  type SearchOrder,
  type SearchScope,
} from "./search.ts";
import { SearchFilterRow } from "./SearchFilterRow.tsx";
import { looksFor, readSearch } from "./searchFilters.ts";
import { searchKey } from "./sideViews.ts";
import { scopeGeneration, useUserId } from "../auth/scope.ts";
import { messagePreview } from "./notify.ts";
import { asGif, type Message } from "./types.ts";
import { MessageContent } from "./MessageContent.tsx";
import { MessageContextView } from "./MessageContext.tsx";
import type { Anchor } from "./messageJump.ts";
import { useKnownChannels } from "../servers/knownChannels.ts";
import { readableMentions, type MentionMember } from "./mentions.ts";
import { plainText } from "./markdown.ts";
import { plainLine } from "./system.ts";
import { BotLabel } from "../components/BotLabel.tsx";
import { formatWhen } from "../components/messageTime.ts";
import {
  mentionRenderer,
  messagePing,
} from "../components/mentionRenderer.tsx";
import { useMentions } from "../components/mentionContext.ts";
import { useServerEmoji } from "../components/serverEmojiContext.ts";
import { BlockedFold } from "../blocks/BlockedFold.tsx";
import { useBlockedRuns } from "../blocks/useBlockedRuns.ts";
import { ChipGroup } from "../components/ui/ChipGroup.tsx";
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
  typed,
  onText,
  people,
  wide,
  elsewhere = wide,
  searchesWide,
  onScope,
  fold,
  onClose,
  closeLabel,
  renderMessage,
  listed,
  onJoin,
}: {
  channelId: string;
  /** It is a forum: the hits are in its posts. */
  forum?: boolean;
  /** What is searched for: the field's text once typing paused. */
  text: string;
  /** The field's text as it is. */
  typed: string;
  onText: (text: string) => void;
  /** Whom a filter can name. */
  people: readonly MentionMember[];
  wide?: WideSearch;
  /** A forum's hits are all in its posts, also without `wide`. */
  elsewhere?: Elsewhere;
  /** The search covers `wide`, not this conversation alone. */
  searchesWide: boolean;
  onScope: (wide: boolean) => void;
  /** Fold the hits of people the user blocks, as the list does (#565). */
  fold: boolean;
  onClose: () => void;
  /** Where that leads, when not back to a chat. */
  closeLabel?: string;
  renderMessage: (message: Message) => ReactNode;
  /** A hit's context hands over to the live list (MessageContextView). */
  listed?: (id: string) => boolean;
  onJoin?: (anchor: Anchor) => void;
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
  // The hit opened in its context, until the query changes underneath it.
  const [opened, setOpened] = useState<{ in: string; id: string } | null>(null);
  const selected = opened?.in === text ? opened.id : null;
  const [order, setOrder] = useState<SearchOrder>("newest");
  const search = readSearch(text, people);
  const resultButtons = useRef(new Map<string, HTMLButtonElement>());
  const lastSelected = useRef<string | null>(null);
  useLayoutEffect(() => {
    if (!selected && lastSelected.current)
      resultButtons.current.get(lastSelected.current)?.focus();
    lastSelected.current = selected;
  }, [selected]);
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
  if (selected)
    return (
      <MessageContextView
        key={selected}
        channelId={channelId}
        messageId={selected}
        onBack={() => setOpened(null)}
        onClose={onClose}
        renderMessage={renderMessage}
        listed={listed}
        onJoin={onJoin}
      />
    );
  return (
    <section className="lr-search" aria-label={t("search.label")}>
      <div className="lr-search-summary">
        {wide ? (
          <ChipGroup
            label={t("search.scope")}
            options={[
              {
                value: "wide",
                label: t(
                  wide.scope.in === "dms"
                    ? "search.allDms"
                    : "search.thisServer",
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
        <button type="button" onClick={onClose} className="lr-search-close">
          {closeLabel ?? t("pane.backToChat")}
        </button>
      </div>
      <SearchFilterRow text={typed} onText={onText} people={people} />
      <div className="lr-search-summary">
        <span role="status">
          {total === undefined
            ? null
            : t("search.results", {
                count: total,
                n: total > TOTAL_MAX ? `${TOTAL_MAX}+` : String(total),
              })}
        </span>
        <ChipGroup
          label={t("search.order")}
          options={[
            { value: "newest", label: t("search.newest") },
            { value: "oldest", label: t("search.oldest") },
          ]}
          value={order}
          onChange={setOrder}
        />
      </div>
      <div
        className="lr-search-results"
        aria-live="polite"
        aria-busy={query.isFetching || undefined}
      >
        {query.isPending ? <p>{t("search.running")}</p> : null}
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
          <p>{t("search.none")}</p>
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
              <article key={message.id}>
                <button
                  type="button"
                  className="lr-search-hit"
                  onClick={() => wide.open(message)}
                >
                  <p>
                    <strong>{place}</strong>
                    <time dateTime={message.created_at}>
                      {formatWhen(message.created_at)}
                    </time>
                  </p>
                  <p>{ts("contentNotice.hidden")}</p>
                </button>
              </article>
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
            <article key={message.id}>
              <button
                type="button"
                ref={(node) => {
                  if (node) resultButtons.current.set(message.id, node);
                  else resultButtons.current.delete(message.id);
                }}
                onClick={() => {
                  if (elsewhere && message.channel_id !== channelId)
                    elsewhere.open(message);
                  else setOpened({ in: text, id: message.id });
                }}
                aria-label={
                  place
                    ? t("search.hitLabelIn", { name, place, text: line })
                    : t("search.hitLabel", { name, text: line })
                }
                className="lr-search-hit"
              >
                <p>
                  <strong>
                    {name}
                    <BotLabel of={message.author} />
                  </strong>
                  {place ? (
                    <span className="lr-search-place">{place}</span>
                  ) : null}
                  <time dateTime={message.created_at}>
                    {formatWhen(message.created_at)}
                  </time>
                </p>
                <p>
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
                </p>
                <span>{t("search.openInContext")}</span>
              </button>
              {message.attachments.length > 0 || gif ? (
                <div className="lr-search-files">
                  <SmallAttachments attachments={message.attachments} />
                  {gif ? <GifMessageButton gif={gif} /> : null}
                </div>
              ) : null}
            </article>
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
