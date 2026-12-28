import { useInfiniteQuery } from "@tanstack/react-query";
import {
  memo,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  type ReactNode,
  type RefObject,
} from "react";
import { ApiError } from "../api/client.ts";
import { scopeGeneration, useUserId } from "../auth/scope.ts";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { useLocalDay } from "../lib/localDay.ts";
import { contextPage, contextRows, type ContextParam } from "./contextPages.ts";
import type { Anchor } from "./messageJump.ts";
import type { Message } from "./types.ts";
import { Button } from "../components/ui/Button.tsx";
import { personName } from "../components/personName.ts";

/** Closer to an end than this, in px, the next page that way is read. */
const PAGE_AHEAD = 400;

export function MessageContextView({
  channelId,
  messageId,
  target = messageId,
  at,
  onBack,
  onClose,
  closeLabel,
  renderMessage,
  placeRef,
  listed,
  onJoin,
  underPills = false,
}: {
  channelId: string;
  /** The message the view is read around. */
  messageId: string;
  /** The message it frames; by default `messageId`. */
  target?: string;
  /** Where it opens: this row this far from the top. By default the framed
   * message in the middle, focused. */
  at?: Anchor;
  /** Back to the search hits; absent when no search led here. */
  onBack?: () => void;
  /** "Zurück zum Chat"; absent, the view has no bar. */
  onClose?: () => void;
  /** By default "Zurück zum Chat". */
  closeLabel?: string;
  renderMessage: (message: Message) => ReactNode;
  /** The row on top as the reader leaves it, for "Zurück zur vorherigen
   * Stelle". */
  placeRef?: RefObject<Anchor | null>;
  /** Whether the live list has this row loaded. */
  listed?: (id: string) => boolean;
  /** The newest message is here and the reader scrolled to a row the live
   * list has: the list takes over at that row (GEL-314). */
  onJoin?: (anchor: Anchor) => void;
  /** The jump pills lie over the view: room for them below the last row. */
  underPills?: boolean;
}) {
  const t = useT(chat);
  const day = useLocalDay();
  const userId = useUserId(),
    generation = scopeGeneration();
  const list = useRef<HTMLDivElement | null>(null);
  const content = useRef<HTMLDivElement | null>(null);
  const query = useInfiniteQuery({
    queryKey: [
      "user",
      userId,
      generation,
      "message-context",
      channelId,
      messageId,
    ],
    queryFn: ({ pageParam, signal }) =>
      contextPage(channelId, pageParam, signal),
    initialPageParam: { around: messageId } as ContextParam,
    getPreviousPageParam: (page) => page.older,
    getNextPageParam: (page) => page.newer,
    enabled: Boolean(userId),
    staleTime: 0,
    retry: false,
  });
  // A page above or below that failed leaves the rows; the context itself
  // failing (the message deleted while open) takes them away.
  const pageFailed =
    query.isFetchPreviousPageError || query.isFetchNextPageError;
  const failed = query.error !== null && !pageFailed;
  const rows =
    query.data && !failed ? contextRows(query.data.pages) : undefined;
  // The row on top and its offset, as the reader left it: kept in place
  // while pages come in above or the rows are read again.
  const kept = useRef<Anchor | null>(null);
  // The scroll position `kept` was read at. When the list stands elsewhere,
  // the reader moved it and their scroll event is still to come.
  const keptAt = useRef<number | null>(null);
  // Where the view set the list itself; a scroll elsewhere is the reader's.
  const setTop = useRef<number | null>(null);
  const positioned = useRef(false);

  const rowTop = (element: HTMLElement) =>
    element.getBoundingClientRect().top -
    list.current!.getBoundingClientRect().top;
  const rowOf = (id: string) =>
    list.current?.querySelector<HTMLElement>(
      `[data-message-id="${CSS.escape(id)}"]`,
    ) ?? null;
  const topRow = (): Anchor | null => {
    const element = list.current;
    if (!element) return null;
    for (const row of element.querySelectorAll<HTMLElement>(
      "[data-message-id]",
    )) {
      const top = rowTop(row);
      if (top + row.offsetHeight > 0)
        return { id: row.dataset.messageId!, offset: Math.round(top) };
    }
    return null;
  };
  const remember = () => {
    kept.current = topRow();
    keptAt.current = list.current?.scrollTop ?? null;
    if (placeRef) placeRef.current = kept.current;
  };
  // Only a real move: writing scrollTop cuts WebKit's momentum scrolling.
  const scrollBy = (delta: number) => {
    const element = list.current!;
    if (Math.abs(delta) < 1) return;
    element.scrollTop += delta;
    setTop.current = element.scrollTop;
  };
  // The row kept where it was, unless the reader moved since: a render
  // between their scroll and its event must not take them back.
  const keep = () => {
    const element = list.current;
    if (
      element &&
      keptAt.current !== null &&
      Math.abs(element.scrollTop - keptAt.current) >= 1
    )
      return;
    const row = kept.current && rowOf(kept.current.id);
    if (row) scrollBy(rowTop(row) - kept.current!.offset);
  };

  useLayoutEffect(() => {
    if (!rows || !list.current) return;
    if (!positioned.current) {
      positioned.current = true;
      const row = rowOf(at?.id ?? target);
      if (at && row) scrollBy(rowTop(row) - at.offset);
      else if (row) {
        row.scrollIntoView({ block: "center" });
        setTop.current = list.current.scrollTop;
        row.focus({ preventScroll: true });
      }
    } else keep();
    remember();
  });
  // Rows measured or grown after they were laid out (a picture, a font)
  // move what is below them: the row on top stays put.
  const resized = useEffectEvent(() => {
    if (!positioned.current) return;
    keep();
    remember();
  });
  useLayoutEffect(() => {
    const element = content.current;
    if (!element) return;
    const observer = new ResizeObserver(() => resized());
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  const fetchOlder = query.fetchPreviousPage,
    fetchNewer = query.fetchNextPage;
  const canOlder =
    query.hasPreviousPage &&
    !query.isFetching &&
    !query.isFetchPreviousPageError;
  const canNewer =
    query.hasNextPage && !query.isFetching && !query.isFetchNextPageError;
  // Near an end, the next page that way: after a scroll, and after a page
  // that left the reader near it still.
  const readOn = () => {
    const element = list.current;
    if (failed || !element || !positioned.current) return;
    if (canOlder && element.scrollTop < PAGE_AHEAD) void fetchOlder();
    else if (
      canNewer &&
      element.scrollHeight - element.scrollTop - element.clientHeight <
        PAGE_AHEAD
    )
      void fetchNewer();
  };
  useEffect(readOn);

  const missing =
    query.error instanceof ApiError &&
    ["not_found", "forbidden"].includes(query.error.code);
  const bar = onBack || onClose;
  return (
    <section
      className="flex min-h-0 flex-1 flex-col"
      aria-label={t("context.label")}
    >
      {bar ? (
        <div className="flex flex-wrap gap-2 border-b p-3">
          {onBack ? (
            <Button onClick={onBack}>{t("context.backToResults")}</Button>
          ) : null}
          {onClose ? (
            <Button onClick={onClose}>
              {closeLabel ?? t("pane.backToChat")}
            </Button>
          ) : null}
        </div>
      ) : null}
      <div
        ref={list}
        className={`min-h-0 flex-1 overflow-y-auto py-3 ${underPills ? "lr-under-pills lr-pill-space" : ""}`}
        style={{ overflowAnchor: "none" }}
        aria-busy={query.isFetching || undefined}
        onScroll={() => {
          const element = list.current;
          if (!element) return;
          // When rows shrink after mount the browser clamps scrollTop to
          // the new end. That scroll is not a request to join the live list.
          const end = element.scrollHeight - element.clientHeight;
          if (
            setTop.current !== null &&
            setTop.current > end &&
            Math.abs(element.scrollTop - end) < 1
          ) {
            setTop.current = element.scrollTop;
            remember();
            return;
          }
          const byReader =
            setTop.current === null ||
            Math.abs(element.scrollTop - setTop.current) >= 1;
          // A move of the view's own reports where the rows were, which
          // may have grown above since: the row on top stays put.
          if (!byReader) {
            keep();
            return;
          }
          setTop.current = null;
          remember();
          readOn();
          if (
            query.isSuccess &&
            !query.hasNextPage &&
            kept.current &&
            listed?.(kept.current.id)
          )
            onJoin?.(kept.current);
        }}
      >
        <div ref={content}>
          {query.isPending ? (
            <p role="status" className="px-4">
              {t("context.loading")}
            </p>
          ) : null}
          {failed ? (
            <div role="alert" className="px-4">
              <p>{t(missing ? "context.missing" : "context.failed")}</p>
              <Button
                onClick={() => void query.refetch()}
                disabled={query.isFetching}
                className="mt-2"
              >
                {t("list.reload")}
              </Button>
            </div>
          ) : null}
          {query.isFetchPreviousPageError ? (
            <PageFailed
              text={t("list.olderFailed")}
              retry={() => void fetchOlder()}
            />
          ) : query.isFetchingPreviousPage ? (
            <p role="status" className="px-4">
              {t("list.loadingOlder")}
            </p>
          ) : null}
          {rows?.map((message) => (
            <ContextRow
              key={message.id}
              message={message}
              found={message.id === target}
              day={day}
              renderMessage={renderMessage}
            />
          ))}
          {query.isFetchNextPageError ? (
            <PageFailed
              text={t("context.newerFailed")}
              retry={() => void fetchNewer()}
            />
          ) : query.isFetchingNextPage ? (
            <p role="status" className="px-4">
              {t("context.loadingNewer")}
            </p>
          ) : null}
        </div>
      </div>
    </section>
  );
}

/** Memoised: the view holds every row it has read, and renders each time it
 * starts and ends reading a page. */
const ContextRow = memo(function ContextRow({
  message,
  found,
  renderMessage,
}: {
  message: Message;
  /** The message the view frames. */
  found: boolean;
  /** Only to render the row's times again when the date changes. */
  day: string;
  renderMessage: (message: Message) => ReactNode;
}) {
  const t = useT(chat);
  return (
    <article
      data-message-id={message.id}
      tabIndex={found ? -1 : undefined}
      aria-label={
        found
          ? t("context.foundLabel", { name: personName(message.author) })
          : undefined
      }
      className={found ? "mx-1 rounded border-2 outline-none" : ""}
      style={
        found
          ? {
              borderColor: "var(--lr-accent)",
              background:
                "color-mix(in srgb, var(--lr-accent) 12%, transparent)",
            }
          : undefined
      }
    >
      {renderMessage(message)}
    </article>
  );
});

function PageFailed({ text, retry }: { text: string; retry: () => void }) {
  const t = useT(chat);
  return (
    <div role="alert" className="px-4 py-2">
      <p>{text}</p>
      <Button onClick={retry} className="mt-2">
        {t("list.reload")}
      </Button>
    </div>
  );
}
