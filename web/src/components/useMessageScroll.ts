// The message list's scrolling: pinned to the newest row until the reader
// scrolls away, opening at the first unread row, keeping the row on top in
// place while older pages or deletes change the rows above it, and asking
// for older pages near the top.

import { useVirtualizer } from "@tanstack/react-virtual";
import {
  useCallback,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useReducer,
  useRef,
  useState,
  type KeyboardEvent,
  type PointerEvent,
  type TouchEvent,
  type UIEvent,
  type WheelEvent,
} from "react";

import {
  AT_END,
  endDistance,
  reachesEnd,
  scrollEndIntent,
  type ScrollPosition,
} from "../messages/scrollPosition.ts";
import {
  UNREAD_SEEK_PAGES,
  UNREAD_SEEK_RETRIES,
  unreadAnchor,
  type ReadMark,
} from "../messages/pages.ts";
import type { Anchor } from "../messages/messageJump.ts";
import type { Message } from "../messages/types.ts";
import { anchoredScrollTop } from "./scrollAnchor.ts";
import { inList, scrollsList } from "./listInput.ts";
import { movesBetweenRows } from "./messageListKeys.ts";
import { goesSideways } from "./swipeGesture.ts";

export function useMessageScroll({
  active,
  items,
  newAfter,
  hasOlder,
  loadingOlder,
  reading,
  hasNewer = false,
  onLoadOlder,
  onLoadNewer,
  ready,
  saved = false,
  loadError,
  onAtLatest,
  onAtEnd,
  latestRequest,
  focusRequest,
  restoreRequest,
  placeRef,
  unreadJump,
  onOpened,
  rowLook,
  estimateSize,
}: {
  active: boolean;
  items: Message[];
  newAfter: ReadMark | null | undefined;
  hasOlder: boolean;
  /** The last row is not the conversation's newest (GEL-1045): nothing is
   * read there, and the list does not follow its end. */
  hasNewer?: boolean;
  loadingOlder: boolean;
  /** A read of the history is in flight: an older page, or the loaded pages
   * read again (a gap, a reconnect). Older pages wait for it. A read again
   * that starts while an older page is on its way cancels that page, often
   * before a render showed `loadingOlder`; once the read ends, the list
   * asks again (GEL-507). */
  reading: boolean;
  onLoadOlder: () => void;
  onLoadNewer?: () => void;
  ready: boolean;
  /** The rows are what this device kept (GEL-339). Where the list opens is
   * decided when the server's replace them. */
  saved?: boolean;
  loadError: "history" | "paging" | "newer" | null;
  /** The list opened and stands at the newest message: it counts as read. */
  onAtLatest: (value: boolean) => void;
  /** Whether it stands there, also while it waits for the read state. */
  onAtEnd?: (value: boolean) => void;
  latestRequest: number;
  focusRequest: { id: string; n: number; focus?: boolean } | null;
  /** Show this loaded row this far from the top again: back to where the
   * reader was, or where a context view handed over (GEL-314). */
  restoreRequest?: (Anchor & { n: number }) | null;
  /** Written with the row on top and its distance from the top. */
  placeRef?: { current: Anchor | null };
  unreadJump: number;
  onOpened: (atUnread: boolean) => void;
  /** How the rows are drawn (the display and the text size): a change gives
   * every row another height at once (GEL-240). */
  rowLook?: string;
  /** A row's height before it is measured. */
  estimateSize: (index: number) => number;
}) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const stickToBottom = useRef(true);
  const contentRef = useRef<HTMLDivElement>(null);
  const lastPosition = useRef<ScrollPosition | null>(null);
  /** The finger on the list: where it landed, its height now, and whether
   * it swipes a message sideways, which scrolls nothing (GEL-341). */
  const touch = useRef<{
    start: { x: number; y: number };
    y: number;
    swipes: boolean | null;
  } | null>(null);
  // A press on the list itself, not a row: its scrollbar (track or thumb).
  // Scrolls while it lasts, and until they come to rest after the release,
  // are the reader's moves, whatever the layout did at the same time; a
  // layout shift raises no pointer event.
  const scrollbarHeld = useRef(false);
  // Scroll events seen, so the release can wait until the scroll rests,
  // and presses made, so only the latest one ends the hold.
  const scrolls = useRef(0);
  const presses = useRef(0);
  const lastRequest = useRef(latestRequest);
  // Older history was asked for; its rows are prepended above `pin`.
  const olderAnchor = useRef(false);
  const lastCount = useRef(0);
  const lastFirst = useRef<string | undefined>(undefined);
  // The rows the virtualizer measured, as committed (not as rendering).
  const itemsRef = useRef(items);
  const pin = useRef<{ id: string; offset: number } | null>(null);
  // The row a prepend or trim must keep in place, held until the reader
  // scrolls: the new rows above it are measured (and grow) in later commits.
  // Not `pin`, which every scroll and layout pass rewrites.
  const hold = useRef<{ id: string; offset: number } | null>(null);
  // Where the held anchor put the list; a scroll elsewhere is the reader's.
  const heldTop = useRef<number | null>(null);
  // Whether the browser put the list exactly at the held position.
  const heldLanded = useRef(false);
  // Whether the hold keeps a row in place because rows vanished. Where the
  // browser clamps that position, the list lost rows below the reader and
  // stands at its end for good: no row still to be laid out moves it back
  // (GEL-490). Not after a prepend or for the opening at the first unread
  // row: their clamp lasts only until the rows above are laid out.
  const heldAfterVanish = useRef(false);
  // The hold that keeps a row in place while every row is drawn anew
  // (GEL-240). The list may be too short for the held position until all are
  // measured: where the browser clamps it, the reader moved nothing.
  const lookHold = useRef<{ id: string; offset: number } | null>(null);
  // The hold that shows the reader's former place again, while it is open
  // whether that is the list's end: rows below it may have an estimated
  // height until they are drawn and measured.
  const restoreHold = useRef<{ id: string; offset: number } | null>(null);
  // With unread messages the list opens at the first of them, which may
  // take older pages first. Until it settled it is not at the newest, so
  // nothing is marked read. `pending` waits for the read state.
  const opening = useRef<"pending" | "seek" | "done">("pending");
  // Pages that arrived for it, and those cancelled on their way.
  const seekPages = useRef(0);
  const seekLost = useRef(0);
  // The first row when the page on its way was asked for.
  const seekingFrom = useRef<string | null>(null);
  const wasReading = useRef(reading);
  const seekBudget = useRef(UNREAD_SEEK_PAGES);
  const wasSaved = useRef(saved);
  const lastJump = useRef(unreadJump);
  const lastLook = useRef(rowLook);
  const handledRestore = useRef(restoreRequest?.n);
  // The height of all rows as of the last layout pass.
  const lastTotal = useRef(0);
  // Whether the last render drew the list where the layout pass will put it.
  const drawnAhead = useRef(false);
  const [, redraw] = useReducer((count: number) => count + 1, 0);

  // Not on the React Compiler; the warning is about memoising its return value.
  // eslint-disable-next-line react-hooks/incompatible-library
  const virtualizer = useVirtualizer({
    count: items.length,
    getScrollElement: () => scrollRef.current,
    estimateSize,
    getItemKey: (index) => items[index]?.id ?? index,
    overscan: 12,
    // Until the list is measured, so that its first render has rows.
    initialRect: { width: 0, height: active ? window.innerHeight : 0 },
  });
  // A pinned list whose rows changed goes to its new end in the layout pass
  // below. Drawn there at once: at the old position, rows would mount only to
  // be thrown away (GEL-1037). Not in other renders, which move nothing.
  const totalSize = virtualizer.getTotalSize();
  if (
    stickToBottom.current &&
    (items !== itemsRef.current || totalSize !== lastTotal.current)
  ) {
    const end =
      totalSize - (virtualizer.scrollRect?.height ?? window.innerHeight);
    if ((virtualizer.scrollOffset ?? 0) < end) {
      virtualizer.scrollOffset = end;
      drawnAhead.current = true;
    }
  }
  // Likewise the stretch around the first unread row, which the layout pass
  // puts a third of the way down: from its top, older pages would load.
  if (hasNewer && ready && newAfter && opening.current !== "done") {
    const first = unreadAnchor(items, newAfter, hasOlder);
    const start =
      first.kind === "row"
        ? virtualizer.measurementsCache[first.index]?.start
        : undefined;
    if (start !== undefined) {
      const viewport = virtualizer.scrollRect?.height ?? window.innerHeight;
      virtualizer.scrollOffset = Math.max(0, start - viewport / 3);
      drawnAhead.current = true;
    }
  }

  useLayoutEffect(() => {
    itemsRef.current = items;
  }, [items]);

  // `pinEnd` is for size changes only. Scroll handlers just read: writing
  // scrollTop while the user scrolls cuts WebKit's momentum scrolling.
  // `readerIntent` is what the reader's input (wheel, key, touch) says about
  // the end, if anything.
  const updateLatest = useCallback(
    (pinEnd = true, readerIntent?: boolean) => {
      const element = scrollRef.current;
      if (!element) return;
      if (pinEnd && stickToBottom.current)
        element.scrollTop = element.scrollHeight;
      const position = {
        top: element.scrollTop,
        height: element.scrollHeight,
        viewport: element.clientHeight,
      };
      // A list that came to stand at its end is at the end, also without a
      // scroll event (a taller window moves no scrollTop) or when this
      // position was recorded between a scripted move and its event, which
      // then sees no move (GEL-464), or because rows below the reader were
      // deleted (GEL-490). Not where the browser clamped a position held
      // for rows added above: those are not laid out yet, and the list
      // moves away from the end as they are.
      if (
        !(hold.current && !heldLanded.current && !heldAfterVanish.current) &&
        !(hold.current && hold.current === restoreHold.current) &&
        reachesEnd(lastPosition.current, position)
      )
        stickToBottom.current = true;
      // The reader's input comes after where the layout put the list since
      // the last recording (a keyboard that closed before its
      // ResizeObserver ran): a move up leaves the end even so.
      if (readerIntent !== undefined) stickToBottom.current = readerIntent;
      if (hasNewer) stickToBottom.current = false;
      lastPosition.current = position;
      // The row at the top and its offset as of the last scroll or resize:
      // what a prepend or a vanished row must not move. From the
      // measurements, not the rendered range: this runs before the
      // virtualizer's own scroll listener, and after a long jump that range
      // still describes the old position.
      const first = virtualizer.getVirtualItemForOffset(element.scrollTop);
      const firstId = first ? itemsRef.current[first.index]?.id : undefined;
      if (first && firstId)
        pin.current = { id: firstId, offset: first.start - element.scrollTop };
      // Row offsets count from the rows' box, below the paging line.
      if (placeRef && pin.current)
        placeRef.current = {
          id: pin.current.id,
          offset: pin.current.offset + (contentRef.current?.offsetTop ?? 0),
        };
      const atEnd =
        active &&
        stickToBottom.current &&
        position.viewport > 16 &&
        endDistance(position) <= AT_END;
      onAtEnd?.(atEnd);
      onAtLatest(atEnd && opening.current === "done");
    },
    [active, hasNewer, onAtLatest, onAtEnd, placeRef, virtualizer],
  );

  // Whether the list is still pinned after a move since the last recording.
  const observeIntent = useCallback((element: HTMLElement) => {
    if (hold.current && hold.current === restoreHold.current) return;
    stickToBottom.current = scrollEndIntent(
      stickToBottom.current,
      lastPosition.current,
      {
        top: element.scrollTop,
        height: element.scrollHeight,
        viewport: element.clientHeight,
      },
      scrollbarHeld.current,
    );
  }, []);

  useLayoutEffect(() => {
    const element = scrollRef.current,
      content = contentRef.current;
    if (!element || !content) return;
    // The viewport also changes when the keyboard model, dock, or search
    // controls resize. History intent stays unless the list comes to stand
    // at its end (updateLatest).
    const observer = new ResizeObserver(() => updateLatest());
    observer.observe(element);
    observer.observe(content);
    updateLatest();
    return () => observer.disconnect();
  }, [updateLatest]);

  useLayoutEffect(() => {
    // Preserve history anchors; while pinned, the end owns resize adjustments.
    virtualizer.shouldAdjustScrollPositionOnItemSizeChange = (
      item,
      _delta,
      instance,
    ) =>
      !stickToBottom.current &&
      // A held anchor sets the position itself, absolutely.
      !hold.current &&
      item.start < (instance.scrollOffset ?? 0);
  }, [virtualizer]);

  const endDrawn =
    virtualizer.getVirtualItems().at(-1)?.index === items.length - 1;
  // Fresh and unclamped: getTotalSize() recomputes the measurements from
  // the sizes measured so far. getOffsetForIndex() would clamp to a scroll
  // height the list has not grown to yet, and so jump (#201).
  const startOf = useCallback(
    (index: number) => {
      virtualizer.getTotalSize();
      return virtualizer.measurementsCache[index]?.start;
    },
    [virtualizer],
  );
  // The reader moved the list: from here on the position is theirs.
  const release = () => {
    hold.current = null;
    heldTop.current = null;
    opening.current = "done";
  };
  // The row on top stays in place while a row in view changes its height: a
  // list at its end would follow that end, and one whose top row grows would
  // keep what is below it. That is right only for a row that shrinks with
  // the pressed control in view, which then stays under the pointer.
  const keepPlace = useCallback((control: Element, grows: boolean) => {
    const list = scrollRef.current;
    if (!list) return;
    const below =
      control.getBoundingClientRect().top >=
      list.getBoundingClientRect().bottom;
    if (!grows && !below) return;
    opening.current = "done";
    stickToBottom.current = false;
    hold.current = pin.current;
    heldTop.current = null;
    // A clamp after it shrank is the list's end, for good.
    heldAfterVanish.current = true;
  }, []);
  // Any difference from where the hold put the list, unless the browser
  // clamped that position: the rows above were not laid out yet, and the
  // browser moves a clamped scrollTop on its own as they are.
  const movedByReader = (top: number) => {
    const list = scrollRef.current;
    const clamped =
      (hold.current === lookHold.current ||
        hold.current === restoreHold.current) &&
      list !== null &&
      list.scrollHeight - list.clientHeight - top < 1;
    return (
      heldTop.current !== null &&
      heldLanded.current &&
      top !== heldTop.current &&
      !clamped
    );
  };
  useLayoutEffect(() => {
    const topBefore = scrollRef.current?.scrollTop;
    if (latestRequest !== lastRequest.current) {
      stickToBottom.current = true;
      lastRequest.current = latestRequest;
      opening.current = "done";
    }
    const readEnded = wasReading.current && !reading;
    wasReading.current = reading;
    if (seekingFrom.current !== null) {
      const from = seekingFrom.current;
      const arrived = items.findIndex((message) => message.id === from) > 0;
      const lost = !arrived && readEnded;
      if (lost) seekLost.current += 1;
      // Without a limit, reads that keep being cancelled would never let
      // the list open.
      if (arrived || (lost && seekLost.current > UNREAD_SEEK_RETRIES))
        seekPages.current += 1;
      if (arrived || lost) seekingFrom.current = null;
    }
    const jumped = unreadJump !== lastJump.current;
    if (jumped) {
      lastJump.current = unreadJump;
      if (newAfter) {
        opening.current = "seek";
        seekBudget.current = seekPages.current + UNREAD_SEEK_PAGES;
      }
    }
    const confirmed = wasSaved.current && !saved;
    // So much was written since the copy was kept that the row on top is not
    // loaded: the list opens as it does without a copy.
    if (
      confirmed &&
      !stickToBottom.current &&
      !items.some((message) => message.id === pin.current?.id)
    ) {
      stickToBottom.current = true;
      opening.current = "pending";
    }
    wasSaved.current = saved;
    if (
      opening.current === "pending" &&
      ready &&
      !saved &&
      newAfter !== undefined
    )
      opening.current = newAfter ? "seek" : "done";
    if (opening.current === "seek" && loadError) opening.current = "done";
    // Where the first unread row goes, once it is loaded (or the pages to
    // look for it are used up: then the oldest loaded one), or a row shown
    // again where the reader had it.
    let toHold: { id: string; offset: number } | null = null;
    if (opening.current === "seek") {
      const anchor = unreadAnchor(items, newAfter ?? null, hasOlder);
      const settled =
        anchor.kind !== "older" || seekPages.current >= seekBudget.current;
      if (settled) {
        opening.current = "done";
        const index =
          anchor.kind === "row"
            ? anchor.index
            : anchor.kind === "older"
              ? 0
              : -1;
        const start = index >= 0 ? startOf(index) : undefined;
        const viewport = scrollRef.current?.clientHeight ?? 0;
        // Where the unread messages begin inside that row: below what the
        // first row carries above its message (the start of the
        // conversation, a day line), at the "Neu" divider.
        const inset =
          contentRef.current?.querySelector<HTMLElement>(
            `[data-index="${index}"] [data-unread-start]`,
          )?.offsetTop ?? 0;
        // Unread rows that fit below the top third stay at the end, where
        // they are all in view and get marked read.
        if (
          start !== undefined &&
          (hasNewer ||
            virtualizer.getTotalSize() - start - inset > (viewport * 2) / 3)
        ) {
          stickToBottom.current = false;
          // Row offsets count from the rows' box, below the paging line.
          const above = contentRef.current?.offsetTop ?? 0;
          // Never above the list's top: a hold the browser clamps counts
          // no scroll as the reader's, so it would pull the list back to
          // the first row at the next change (GEL-122, a channel never read
          // opens at its first row).
          toHold = {
            id: items[index]!.id,
            offset: Math.min(Math.round(viewport / 3) - above - inset, start),
          };
        }
        onOpened(toHold !== null);
      }
    }
    // The reader moved the list since the hold was applied, possibly before
    // the scroll event fired: even one pixel is theirs.
    if (scrollRef.current && movedByReader(scrollRef.current.scrollTop))
      release();
    const prepended = olderAnchor.current && items.length > lastCount.current;
    const firstChanged =
      lastFirst.current !== undefined && items[0]?.id !== lastFirst.current;

    const lookChanged = rowLook !== lastLook.current;
    lastLook.current = rowLook;

    if (prepended) {
      // Keep the row that was on top at the same place, offset included,
      // also while the new rows above it are measured in later commits.
      olderAnchor.current = false;
      hold.current = pin.current;
      heldAfterVanish.current = false;
    } else if (stickToBottom.current) {
      // Native bottom pin below owns the end. scrollToIndex's asynchronous
      // measurement retries can otherwise pull a measured list back upwards.
      hold.current = null;
      heldTop.current = null;
    } else if (lookChanged && pin.current) {
      // Every row is measured again, the one on top too.
      hold.current = lookHold.current = pin.current;
      heldAfterVanish.current = false;
    } else if (
      (items.length < lastCount.current || firstChanged || confirmed) &&
      pin.current
    ) {
      // A row vanished (own delete or WS), or the oldest rows moved out of
      // the list. Keep the first visible id at the same offset so the list
      // does not jump. A hold still in place keeps its reason: the rows of
      // an older page, or those above the first unread row, may still be
      // laid out, and their clamp still does not count. (A delete that
      // clamps the list moved it, which ended that hold: see above.)
      heldAfterVanish.current =
        hold.current === null || heldAfterVanish.current;
      hold.current = pin.current;
    }
    if (restoreRequest && restoreRequest.n !== handledRestore.current) {
      handledRestore.current = restoreRequest.n;
      const place = {
        id: restoreRequest.id,
        offset: restoreRequest.offset - (contentRef.current?.offsetTop ?? 0),
      };
      if (anchoredScrollTop(items, place, startOf) !== undefined) {
        opening.current = "done";
        stickToBottom.current = false;
        toHold = restoreHold.current = place;
      }
    }
    if (toHold) {
      hold.current = toHold;
      heldAfterVanish.current = false;
    }
    if (hold.current && scrollRef.current) {
      const top = anchoredScrollTop(items, hold.current, startOf);
      if (top === undefined) {
        // The row itself is gone: nothing left to hold.
        hold.current = null;
        heldTop.current = null;
      } else {
        scrollRef.current.scrollTop = top;
        heldTop.current = scrollRef.current.scrollTop;
        // In WebKit the virtual list writes the corrections it held during
        // wheel input when that ends, from the offset it knows. Before the
        // scroll event of a jump that is the old one: back to there.
        if (toHold && jumped) {
          virtualizer.scrollOffset = heldTop.current;
          redraw();
        }
        heldLanded.current = Math.abs(heldTop.current - top) < 1;
        // Rows vanished (or one was folded) and the browser clamps the held
        // position: the list stands at its end, and nothing is left to hold.
        // A hold kept would take the reader's next scroll for the browser's
        // (movedByReader) and pull the list back at the next change
        // (GEL-518). Not while rows measured in this commit still wait to be
        // laid out: the clamp may be theirs, and the commit that lays them
        // out runs this again and decides.
        if (
          heldAfterVanish.current &&
          !heldLanded.current &&
          virtualizer.getTotalSize() === totalSize
        ) {
          hold.current = null;
          heldTop.current = null;
        }
      }
    }

    updateLatest();
    // Drawn ahead, the list went elsewhere (to the first unread row).
    // The scroll event tells the virtual list, except where the list already
    // stood there.
    if (
      drawnAhead.current &&
      !stickToBottom.current &&
      topBefore !== undefined &&
      scrollRef.current?.scrollTop === topBefore
    ) {
      virtualizer.scrollOffset = topBefore;
      redraw();
    }
    drawnAhead.current = false;
    lastTotal.current = totalSize;
    lastCount.current = items.length;
    lastFirst.current = items[0]?.id;
    // `updateLatest()` pinned the row at scrollTop. Not the first rendered
    // row: that can be an overscan row far above the viewport.
  }, [
    items,
    virtualizer,
    startOf,
    updateLatest,
    totalSize,
    latestRequest,
    unreadJump,
    restoreRequest,
    newAfter,
    ready,
    saved,
    hasOlder,
    hasNewer,
    reading,
    loadError,
    onOpened,
    rowLook,
  ]);

  const settlePlace = useEffectEvent(() => {
    const element = scrollRef.current;
    const place = restoreHold.current;
    if (!element || !place || !endDrawn) return;
    // Rows measured in this commit wait to be laid out, and during a scroll
    // a drawn row may not be measured yet.
    if (virtualizer.getTotalSize() !== totalSize) return;
    const rows =
      contentRef.current?.querySelectorAll<HTMLElement>("[data-index]");
    for (const row of rows ?? []) {
      const size =
        virtualizer.measurementsCache[Number(row.dataset.index)]?.size;
      if (size === undefined || Math.abs(row.offsetHeight - size) >= 1) return;
    }
    restoreHold.current = null;
    if (hold.current !== place) return;
    const top = anchoredScrollTop(items, place, startOf);
    if (
      top === undefined ||
      top < element.scrollHeight - element.clientHeight - AT_END
    )
      return;
    // A former place the list cannot scroll down to is its end, which then
    // follows the newest message again.
    stickToBottom.current = true;
    hold.current = null;
    heldTop.current = null;
    updateLatest();
  });
  useLayoutEffect(() => settlePlace());

  // Older pages until the last read message is loaded, also when
  // "Springen" adds pages to look through.
  useEffect(() => {
    if (
      opening.current !== "seek" ||
      !ready ||
      !hasOlder ||
      loadingOlder ||
      reading ||
      loadError ||
      seekPages.current >= seekBudget.current ||
      unreadAnchor(items, newAfter ?? null, hasOlder).kind !== "older"
    )
      return;
    seekingFrom.current = items[0]?.id ?? "";
    onLoadOlder();
  }, [
    items,
    newAfter,
    hasOlder,
    loadingOlder,
    reading,
    loadError,
    ready,
    onLoadOlder,
    unreadJump,
  ]);

  const [highlighted, setHighlighted] = useState<string | null>(null);
  const handledFocus = useRef(focusRequest?.n);
  // A jump takes the focus along, as one into a context does: from a hit or
  // a reply to the message, once its row is drawn.
  const focusing = useRef<string | null>(null);
  const focusTarget = useEffectEvent(() => {
    if (focusing.current === null) return;
    const index = items.findIndex((message) => message.id === focusing.current);
    const row = scrollRef.current?.querySelector<HTMLElement>(
      `[data-index="${index}"] .lr-message-row`,
    );
    if (!row) return;
    focusing.current = null;
    if (!row.contains(document.activeElement))
      row.focus({ preventScroll: true });
  });
  useLayoutEffect(() => focusTarget());
  useEffect(() => {
    if (!focusRequest || focusRequest.n === handledFocus.current) return;
    handledFocus.current = focusRequest.n;
    const index = itemsRef.current.findIndex(
      (message) => message.id === focusRequest.id,
    );
    if (index < 0) return;
    // A jump into history is the reader's position, not the end's. One to
    // the newest row from the end stays there: the row may grow (its
    // editor, GEL-188), and the list is still at its newest message.
    const stays =
      stickToBottom.current && index === itemsRef.current.length - 1;
    stickToBottom.current = stays;
    hold.current = null;
    heldTop.current = null;
    opening.current = "done";
    virtualizer.scrollToIndex(index, { align: "center" });
    setHighlighted(focusRequest.id);
    focusing.current = focusRequest.focus ? focusRequest.id : null;
    focusTarget();
    const done = window.setTimeout(() => {
      focusing.current = null;
      setHighlighted(null);
    }, 2000);
    return () => window.clearTimeout(done);
  }, [focusRequest, virtualizer]);

  const firstVisible = virtualizer.getVirtualItems()[0]?.index ?? 0;
  const firstId = items[0]?.id;
  useEffect(() => {
    if (!active || !ready || !hasOlder || loadingOlder || reading || loadError)
      return;
    if (firstVisible > 4) return;
    // The virtualizer reads the position also when a scroll came to rest, so
    // it may render a move to the first rows before that move's own scroll
    // event. That event then changes no first row, and this would not run
    // again: the move counts already here.
    if (scrollRef.current) observeIntent(scrollRef.current);
    // First paint is pinned to the newest row; do not walk older pages
    // until the user actually scrolls up.
    if (stickToBottom.current) return;
    olderAnchor.current = true;
    onLoadOlder();
  }, [
    active,
    firstVisible,
    firstId,
    hasOlder,
    loadingOlder,
    reading,
    onLoadOlder,
    observeIntent,
    ready,
    loadError,
  ]);

  // Near the last row, the page below it; again if that left it near.
  const lastVisible = virtualizer.getVirtualItems().at(-1)?.index ?? 0;
  useEffect(() => {
    if (!active || !ready || reading || loadError) return;
    if (lastVisible >= items.length - 5) onLoadNewer?.();
  }, [active, ready, reading, loadError, lastVisible, items, onLoadNewer]);

  return {
    scrollRef,
    contentRef,
    virtualizer,
    highlighted,
    keepPlace,
    /** The list's own listeners: what the reader does decides between the
     * newest row and a place in the history. */
    handlers: {
      onWheelCapture: (event: WheelEvent<HTMLDivElement>) => {
        if (
          (event.target instanceof Element &&
            event.target.closest("dialog:modal")) ||
          // A text attachment's own scrolling, or a menu portaled out of
          // its row, leaves the list where it is.
          !scrollsList(
            event.target,
            event.currentTarget,
            event.deltaY < 0 ? "up" : "down",
          )
        )
          return;
        release();
        updateLatest(
          false,
          event.deltaY < 0 &&
            event.currentTarget.scrollHeight >
              event.currentTarget.clientHeight + 16
            ? false
            : event.deltaY > 0 &&
                lastPosition.current &&
                endDistance(lastPosition.current) < 96
              ? true
              : undefined,
        );
      },
      onKeyDownCapture: (event: KeyboardEvent<HTMLDivElement>) => {
        if (
          (event.target instanceof HTMLElement &&
            event.target.closest(
              "dialog:modal,input,textarea,select,[contenteditable='true']",
            )) ||
          // The action menu, portaled out of its row, has its own arrow keys.
          !inList(event.target, event.currentTarget)
        )
          return;
        release();
        updateLatest(
          false,
          ["ArrowUp", "PageUp", "Home"].includes(event.key) &&
            // ↑ that moves the focus to the message above often moves no
            // list: its scroll event, if any, decides (GEL-438).
            !movesBetweenRows(event, contentRef.current) &&
            event.currentTarget.scrollHeight >
              event.currentTarget.clientHeight + 16
            ? false
            : event.key === "End"
              ? true
              : undefined,
        );
      },
      onTouchStartCapture: (event: TouchEvent<HTMLDivElement>) => {
        if (
          event.target instanceof Element &&
          event.target.closest("dialog:modal")
        )
          return;
        const finger = event.touches[0];
        touch.current = finger
          ? {
              start: { x: finger.clientX, y: finger.clientY },
              y: finger.clientY,
              // Any other touch may scroll the list from its first pixel.
              swipes:
                event.target instanceof Element &&
                event.target.closest("[data-swipe]")
                  ? null
                  : false,
            }
          : null;
      },
      onTouchMoveCapture: (event: TouchEvent<HTMLDivElement>) => {
        if (
          event.target instanceof Element &&
          event.target.closest("dialog:modal")
        )
          return;
        const finger = event.touches[0];
        const held = touch.current;
        if (!finger || !held) return;
        const current = finger.clientY;
        held.swipes ??= goesSideways(held.start, {
          x: finger.clientX,
          y: current,
        });
        if (held.swipes !== false) return;
        release();
        const intent =
          current > held.y &&
          event.currentTarget.scrollHeight >
            event.currentTarget.clientHeight + 16
            ? false
            : current < held.y &&
                lastPosition.current &&
                endDistance(lastPosition.current) < 96
              ? true
              : undefined;
        held.y = current;
        updateLatest(false, intent);
      },
      onTouchEndCapture: () => {
        touch.current = null;
      },
      onPointerDownCapture: (event: PointerEvent<HTMLDivElement>) => {
        // The main button on the list itself, not a row: its scrollbar. A
        // right press opens a context menu, which may take the release.
        if (event.button !== 0 || event.target !== event.currentTarget) return;
        release();
        scrollbarHeld.current = true;
        const press = ++presses.current;
        const end = () => {
          if (presses.current === press) scrollbarHeld.current = false;
        };
        const view = event.currentTarget.ownerDocument.defaultView;
        if (!view) return;
        const stop = () => {
          view.removeEventListener("pointerup", done, true);
          view.removeEventListener("pointercancel", done, true);
          view.removeEventListener("blur", lost);
        };
        // The window lost focus mid-press: no release may ever come.
        const lost = () => {
          stop();
          end();
        };
        // A track click animates its jump over several frames after the
        // release (about nine in Chromium): the press lasts until the list
        // has had no scroll event for two frames, at most a second.
        const done = () => {
          stop();
          let seen = scrolls.current,
            quiet = 0,
            frames = 0;
          const rest = () => {
            frames++;
            if (scrolls.current !== seen) {
              seen = scrolls.current;
              quiet = 0;
            } else quiet++;
            if (quiet >= 2 || frames >= 60) end();
            else view.requestAnimationFrame(rest);
          };
          view.requestAnimationFrame(rest);
        };
        view.addEventListener("pointerup", done, true);
        view.addEventListener("pointercancel", done, true);
        view.addEventListener("blur", lost);
      },
      onScrollCapture: (event: UIEvent<HTMLDivElement>) => {
        if (event.target !== event.currentTarget) return;
        scrolls.current++;
        const element = scrollRef.current;
        if (!element) return;
        // Momentum or a scrollbar drag moved it away from the held anchor.
        if (movedByReader(element.scrollTop)) release();
        // Observe intent before virtualizer measurement adjusts the geometry.
        observeIntent(element);
        updateLatest(false);
      },
    },
  };
}
