import { keepPreviousData, useInfiniteQuery } from "@tanstack/react-query";
import {
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { searchMessages, type SearchScope } from "./search.ts";
import { searchKey } from "./sideViews.ts";
import { scopeGeneration, useUserId } from "../auth/scope.ts";
import { messagePreview } from "./notify.ts";
import type { Message } from "./types.ts";
import { MessageContent } from "./MessageContent.tsx";
import { MessageContextView } from "./MessageContext.tsx";
import type { Anchor } from "./messageJump.ts";
import { useKnownChannels } from "../servers/knownChannels.ts";
import { readableMentions, type MentionMember } from "./mentions.ts";
import { plainText } from "./markdown.ts";
import { plainLine } from "./system.ts";
import { searchTerms } from "./searchTerms.ts";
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
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { personName } from "../components/personName.ts";

/** What a conversation's search covers beyond it (GEL-137). */
export type WideSearch = {
  scope: Exclude<SearchScope, { in: "channel" }>;
  /** Names the conversation a hit is in. */
  place: (message: Message) => string;
  /** Opens another conversation at this message. */
  open: (message: Message) => void;
  /** Who the hits can mention, when not the open conversation's members. */
  members?: readonly MentionMember[];
};

/**
 * The hits for `q` in one conversation, or in all of `wide`, shown where its
 * history was. The query is typed into the header's search field (#377);
 * this only lists.
 */
export function MessageSearch({
  channelId,
  q,
  wide,
  searchesWide,
  onScope,
  fold,
  onClose,
  renderMessage,
  listed,
  onJoin,
}: {
  channelId: string;
  q: string;
  wide?: WideSearch;
  /** The search covers `wide`, not this conversation alone. */
  searchesWide: boolean;
  onScope: (wide: boolean) => void;
  /** Fold the hits of people the user blocks, as the list does (#565). */
  fold: boolean;
  onClose: () => void;
  renderMessage: (message: Message) => ReactNode;
  /** A hit's context hands over to the live list (MessageContextView). */
  listed?: (id: string) => boolean;
  onJoin?: (anchor: Anchor) => void;
}) {
  const t = useT(chat);
  const userId = useUserId();
  const mentionable = useMentions();
  const { roles, me } = mentionable;
  const members = (searchesWide && wide?.members) || mentionable.members;
  const channels = useKnownChannels();
  const serverEmoji = useServerEmoji();
  const generation = scopeGeneration();
  // The hit opened in its context, until the query changes underneath it.
  const [opened, setOpened] = useState<{ q: string; id: string } | null>(null);
  const selected = opened?.q === q ? opened.id : null;
  const resultButtons = useRef(new Map<string, HTMLButtonElement>());
  const lastSelected = useRef<string | null>(null);
  useLayoutEffect(() => {
    if (!selected && lastSelected.current)
      resultButtons.current.get(lastSelected.current)?.focus();
    lastSelected.current = selected;
  }, [selected]);
  const scope: SearchScope =
    searchesWide && wide ? wide.scope : { in: "channel", channelId };
  const query = useInfiniteQuery({
    queryKey: searchKey({ userId, generation }, scope, q),
    // Each page keeps the query it answers, for the words it marks.
    queryFn: async ({ pageParam, signal }) => ({
      ...(await searchMessages(scope, q, pageParam, signal)),
      q,
    }),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (page) => {
      const oldest = page.messages[0];
      return page.has_more && oldest
        ? `${oldest.created_at}|${oldest.id}`
        : undefined;
    },
    enabled: Boolean(userId && q),
    retry: false,
    staleTime: 0,
    // Typing on keeps the last hits instead of flashing "Suche läuft…".
    placeholderData: keepPreviousData,
  });
  const pages = query.data?.pages;
  const rows = useMemo(
    () => pages?.flatMap((page) => [...page.messages].reverse()) ?? [],
    [pages],
  );
  const runs = useBlockedRuns(rows, fold);
  // Runs opened with "Anzeigen", by their first hit.
  const [unfolded, setUnfolded] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
  // Typing on keeps the last hits: they mark the words they were found by.
  const shownQ = pages?.[0]?.q ?? q;
  const terms = useMemo(() => searchTerms(shownQ), [shownQ]);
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
                label: t(
                  wide.scope.in === "dms"
                    ? "search.thisConversation"
                    : "search.thisChannel",
                ),
              },
            ]}
            value={searchesWide ? "wide" : "conversation"}
            onChange={(value) => onScope(value === "wide")}
          />
        ) : (
          <span>{t("search.summary")}</span>
        )}
        <button type="button" onClick={onClose} className="lr-search-close">
          {t("pane.backToChat")}
        </button>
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
        {query.isSuccess && rows.length === 0 ? (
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
          const place = wide?.place(message);
          const name = personName(message.author);
          const text =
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
                  if (wide && message.channel_id !== channelId)
                    wide.open(message);
                  else setOpened({ q, id: message.id });
                }}
                aria-label={
                  place
                    ? t("search.hitLabelIn", { name, place, text })
                    : t("search.hitLabel", { name, text })
                }
                className="lr-search-hit"
              >
                <p>
                  <strong>{name}</strong>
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
                      highlight={terms}
                    />
                  )}
                </p>
                <span>{t("search.openInContext")}</span>
              </button>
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
              query.isFetchingNextPage ? "search.loadingMore" : "search.older",
            )}
          </button>
        ) : null}
      </div>
    </section>
  );
}
