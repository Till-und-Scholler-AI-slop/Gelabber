// The message list is one Tab stop (GEL-438). Of the messages and what
// they hold (links, pictures, reactions, the action bar) one element at a
// time is in the page's Tab order, and Tab enters the list there. While
// focus is in a message its controls are in the Tab order too (GEL-104):
// Tab goes on through them and leaves the list after the last one. The
// arrow keys move: ↑ and ↓ between messages, → or Enter from a message into
// its controls, ← and → among them, ← from the first one or Esc back to the
// message, and Esc from there to the composer. Page Up and Page Down move by
// as many messages as are in view. Home and End scroll the list to its start
// or end and take focus to the first or last message. The stop roves: it
// stays where focus was last, so Tab out and Shift+Tab back lands there
// again. What a key does to the focused message: messageKeys.ts.
//
// The keys follow the WAI-ARIA layout grid (one Tab stop, arrow keys
// inside, Enter into a cell's controls and Esc out of them). The list
// stays a log, which announces new messages, and each message is an
// article named by its author and time (MessageRow), as in a feed.
//
// The controls come from many components, so the stop is kept in the DOM,
// not in their props: every focusable element under the rows gets
// tabindex -1, except the stop and what is in the message with the focus,
// which get 0. An open editor and what opens over the page (a dialog) keep
// their own Tab order and keys.

import {
  useLayoutEffect,
  useRef,
  type FocusEvent,
  type KeyboardEvent,
  type RefObject,
} from "react";

import { focusComposer } from "./composerFocus.ts";
import { previewTakesEscape } from "../theme/preview.ts";

/** A message: MessageRow's root. */
const MESSAGE = ".lr-message-row";
/** A row's box in the list, numbered by `data-index`. */
const BOX = "[data-index]";
const FOCUSABLE = [
  "a[href]",
  "button",
  "input",
  "select",
  "textarea",
  "summary",
  "audio[controls]",
  "video[controls]",
  "iframe",
  "[contenteditable='true']",
  "[tabindex]",
  // A code block or a long text attachment that scrolls: Chromium puts a
  // scroller without focusable content in the Tab order by itself.
  "pre",
].join(",");
/** Keeps its own Tab order and keys. */
const OWN_ORDER = ".lr-message-edit, dialog";
/** Controls that use the arrow keys, Home and End themselves. */
const OWN_ARROWS = "audio, video, pre";

/** The element of a row that a key press was made on, if the list's keys
 *  may take it: none on an open editor or with a modifier held. */
function rowTarget(
  event: KeyboardEvent<HTMLElement>,
  content: HTMLElement,
): HTMLElement | null {
  if (
    event.defaultPrevented ||
    event.altKey ||
    event.ctrlKey ||
    event.metaKey ||
    event.shiftKey ||
    event.nativeEvent.isComposing
  )
    return null;
  const target = event.target;
  if (
    !(target instanceof HTMLElement) ||
    !content.contains(target) ||
    target.closest(OWN_ORDER) ||
    !target.closest(BOX)
  )
    return null;
  return target;
}

/** The keys that move the focus between messages, and which way. */
const ROW_STEPS: Partial<Record<string, 1 | -1>> = {
  ArrowUp: -1,
  ArrowDown: 1,
  PageUp: -1,
  PageDown: 1,
};

/** Whether the key moves the focus between messages, rather than scrolling
 *  the list: the list moves only as far as that message needs, and its
 *  scroll event tells whether it did. */
export function movesBetweenRows(
  event: KeyboardEvent<HTMLElement>,
  content: HTMLElement | null,
): boolean {
  if (!ROW_STEPS[event.key]) return false;
  const target = content && rowTarget(event, content);
  return !!target && !target.matches(OWN_ARROWS);
}

type Box = { box: HTMLElement; index: number; target: HTMLElement };

function visible(element: HTMLElement): boolean {
  return typeof element.checkVisibility === "function"
    ? element.checkVisibility()
    : element.getClientRects().length > 0;
}

export class MessageListStop {
  /** The one element of the rows in the Tab order. */
  private stop: HTMLElement | null = null;
  /** Placed by focus, not by the list: kept while it is drawn. */
  private chosen = false;
  /** The row of the last stop focus placed. */
  private stopIndex: number | null = null;
  /** What had focus in the rows, until focus went elsewhere. */
  private focused: HTMLElement | null = null;
  /** A row asked for by a key, to focus once it is drawn. */
  private pending: { id: string; step: 1 | -1 } | null = null;
  /** The tabindex attribute as the component set it, of what we changed. */
  private readonly original = new WeakMap<Element, string | null>();
  private readonly observer: MutationObserver;

  constructor(
    private readonly content: HTMLElement,
    private readonly scroller: HTMLElement,
    /** The message ids in list order, by `data-index`. */
    private readonly ids: () => readonly string[],
    private readonly scrollToIndex: (index: number) => void,
  ) {
    this.observer = new MutationObserver((records) => this.changed(records));
    this.observer.observe(content, {
      subtree: true,
      childList: true,
      attributes: true,
      attributeFilter: ["tabindex", "disabled", "href", "hidden"],
    });
    this.apply();
  }

  disconnect(): void {
    this.observer.disconnect();
  }

  private changed(records: MutationRecord[]): void {
    this.components(records);
    this.apply();
  }

  /** Changes the components made: apply() takes the records of its own
   *  writes before they get here. */
  private components(records: MutationRecord[]): void {
    for (const record of records) {
      const element = record.target;
      if (
        record.attributeName !== "tabindex" ||
        !(element instanceof HTMLElement) ||
        !this.original.has(element)
      )
        continue;
      // The component set it since, also to the value we wrote: that is
      // its Tab order now.
      this.original.set(element, element.getAttribute("tabindex"));
    }
  }

  private originalTabIndex(element: HTMLElement): string | null {
    return this.original.has(element)
      ? (this.original.get(element) ?? null)
      : element.getAttribute("tabindex");
  }

  /** A control of a message: in the Tab order were it not for the list. */
  private isControl(element: HTMLElement): boolean {
    if (element.matches(MESSAGE) || element.closest(OWN_ORDER)) return false;
    if (element.matches(":disabled")) return false;
    const tabIndex = this.originalTabIndex(element);
    if (tabIndex !== null && Number(tabIndex) < 0) return false;
    if (element.matches("pre"))
      return (
        element.scrollHeight > element.clientHeight ||
        element.scrollWidth > element.clientWidth
      );
    return true;
  }

  private canHoldStop(element: HTMLElement): boolean {
    return (
      this.content.contains(element) &&
      (element.matches(MESSAGE) || this.isControl(element)) &&
      // Tab skips what is not drawn: a hidden stop would leave the list
      // none.
      visible(element)
    );
  }

  /** What a row offers to focus: its message, else (a folded run of
   *  blocked messages) its first control. */
  private targetOf(box: HTMLElement): HTMLElement | null {
    return (
      box.querySelector<HTMLElement>(MESSAGE) ??
      [...box.querySelectorAll<HTMLElement>(FOCUSABLE)].find(
        (element) => this.isControl(element) && visible(element),
      ) ??
      null
    );
  }

  /** The controls of a message, in the order they are drawn. */
  private controlsOf(box: HTMLElement): HTMLElement[] {
    if (!box.querySelector(MESSAGE)) return [];
    return [...box.querySelectorAll<HTMLElement>(FOCUSABLE)].filter(
      (element) => this.isControl(element) && visible(element),
    );
  }

  /** The drawn rows that can take focus, in list order. */
  private boxes(): Box[] {
    const boxes: Box[] = [];
    for (const box of this.content.querySelectorAll<HTMLElement>(BOX)) {
      if (box.parentElement !== this.content) continue;
      const target = this.targetOf(box);
      if (target) boxes.push({ box, index: Number(box.dataset.index), target });
    }
    return boxes.sort((a, b) => a.index - b.index);
  }

  /** Where the stop goes when no focus placed it, or its element is gone:
   *  the row in view nearest to where it was, else the newest in view. */
  private fallback(): HTMLElement | null {
    const boxes = this.boxes();
    const view = this.scroller.getBoundingClientRect();
    const inView = boxes.filter(({ box }) => {
      const rect = box.getBoundingClientRect();
      return rect.bottom > view.top && rect.top < view.bottom;
    });
    const pool = inView.length > 0 ? inView : boxes;
    const near = this.stopIndex;
    if (near === null || pool.length === 0) return pool.at(-1)?.target ?? null;
    return pool.reduce((best, candidate) =>
      Math.abs(candidate.index - near) < Math.abs(best.index - near)
        ? candidate
        : best,
    ).target;
  }

  private write(element: HTMLElement, value: string): void {
    if (element.getAttribute("tabindex") === value) return;
    if (!this.original.has(element))
      this.original.set(element, element.getAttribute("tabindex"));
    element.setAttribute("tabindex", value);
  }

  /** Brings the rows' Tab order in line with the stop. */
  private apply(): void {
    if (!this.content.isConnected) return;
    // What the components changed since the last records, before ours
    // join them.
    this.components(this.observer.takeRecords());
    this.resolvePending();
    let stop = this.stop;
    if (!stop || !this.chosen || !this.canHoldStop(stop)) {
      this.chosen = false;
      stop = this.fallback();
    }
    this.stop = stop;
    const entered = this.enteredBox();
    for (const element of this.content.querySelectorAll<HTMLElement>(
      FOCUSABLE,
    )) {
      if (element.closest(OWN_ORDER)) continue;
      const takesFocus = element.matches(MESSAGE) || this.isControl(element);
      if (element === stop || (takesFocus && entered?.contains(element)))
        this.write(element, "0");
      // Every code block: one too narrow to scroll now may scroll after a
      // resize, which changes nothing here.
      else if (takesFocus || element.matches("pre")) this.write(element, "-1");
    }
    // Ours, not the components'.
    this.observer.takeRecords();
    // The focused element went with its row (scrolled out of the drawn
    // range, deleted): focus stays in the list instead of on the page.
    const active = document.activeElement;
    if (
      this.focused &&
      !this.focused.isConnected &&
      (active === null || active === document.body) &&
      stop
    )
      stop.focus({ preventScroll: true });
  }

  /** The row with the focus, whose controls Tab goes through; none while it
   *  is in an open editor, which has its own order. */
  private enteredBox(): HTMLElement | null {
    const focused = this.focused;
    if (!focused || !this.content.contains(focused)) return null;
    return focused.closest(OWN_ORDER) ? null : focused.closest(BOX);
  }

  private resolvePending(): void {
    const pending = this.pending;
    if (!pending) return;
    const index = this.ids().indexOf(pending.id);
    // Focus went on elsewhere since the key (a click, a shortcut): the row
    // asked for must not take it back.
    const active = document.activeElement;
    const elsewhere =
      active !== null &&
      active !== document.body &&
      !this.scroller.contains(active);
    if (index < 0 || elsewhere) {
      this.pending = null;
      return;
    }
    // Not drawn yet: on a later change.
    if (!this.content.querySelector(`:scope > [data-index="${index}"]`)) return;
    this.pending = null;
    this.drawnFrom(index, pending.step)?.target.focus({ preventScroll: true });
  }

  /** The drawn row at `index`, else the next one that way: past rows
   *  without a message (hidden blocked ones). */
  private drawnFrom(index: number, step: 1 | -1): Box | undefined {
    const boxes = this.boxes();
    return step === 1
      ? boxes.find((box) => box.index >= index)
      : boxes.findLast((box) => box.index <= index);
  }

  private setStop(element: HTMLElement): void {
    this.stop = element;
    this.chosen = true;
    const box = element.closest<HTMLElement>(BOX);
    this.stopIndex = box ? Number(box.dataset.index) : null;
    this.apply();
  }

  focusIn(event: FocusEvent<HTMLElement>): void {
    const target = event.target;
    if (!(target instanceof HTMLElement) || !this.content.contains(target))
      return;
    this.focused = target;
    if (target.closest(OWN_ORDER)) {
      // In the editor: the stop is its message.
      const box = target.closest<HTMLElement>(BOX);
      const message = box?.querySelector<HTMLElement>(MESSAGE);
      if (message) this.setStop(message);
      return;
    }
    if (this.canHoldStop(target)) this.setStop(target);
  }

  focusOut(event: FocusEvent<HTMLElement>): void {
    const target = event.target;
    const next = event.relatedTarget;
    if (next instanceof Node && this.content.contains(next)) return;
    if (next) {
      this.focused = null;
      this.apply();
      return;
    }
    // Focus went to the page: by a click there, or because its element was
    // removed, which apply() answers.
    queueMicrotask(() => {
      if (!target.isConnected || this.focused !== target) return;
      this.focused = null;
      this.apply();
    });
  }

  private focusRow(target: HTMLElement): void {
    target.focus({ preventScroll: true });
    target.scrollIntoView({ block: "nearest" });
  }

  keyDown(event: KeyboardEvent<HTMLElement>): void {
    this.pending = null;
    const target = rowTarget(event, this.content);
    const box = target?.closest<HTMLElement>(BOX);
    if (!target || !box) return;
    const message = box.querySelector<HTMLElement>(MESSAGE);
    const onMessage = target === message;
    const ownArrows = target.matches(OWN_ARROWS);
    switch (event.key) {
      case "ArrowUp":
      case "ArrowDown":
      case "PageUp":
      case "PageDown": {
        if (ownArrows) return;
        const rows = event.key.startsWith("Page") ? this.rowsInView() : 1;
        this.move(event, box, ROW_STEPS[event.key]!, rows);
        return;
      }
      case "ArrowRight":
      case "ArrowLeft": {
        if (ownArrows || !message) return;
        const controls = this.controlsOf(box);
        const at = controls.indexOf(target);
        const next =
          event.key === "ArrowRight"
            ? onMessage
              ? controls[0]
              : controls[at + 1]
            : onMessage
              ? undefined
              : at > 0
                ? controls[at - 1]
                : message;
        event.preventDefault();
        next?.focus();
        return;
      }
      case "Enter": {
        if (!onMessage) return;
        const first = this.controlsOf(box)[0];
        if (!first) return;
        event.preventDefault();
        first.focus();
        return;
      }
      case "Escape": {
        if (previewTakesEscape(event.nativeEvent)) return;
        // Not also the page's Esc (marking the conversation read), which is
        // left to it where no composer takes the focus.
        if (message && !onMessage) {
          event.preventDefault();
          message.focus();
        } else if (focusComposer()) event.preventDefault();
        return;
      }
      case "Home":
      case "End": {
        if (ownArrows) return;
        const ids = this.ids();
        if (ids.length === 0) return;
        const index = event.key === "Home" ? 0 : ids.length - 1;
        const step = event.key === "Home" ? 1 : -1;
        // The list's start or end at once, not the key's animated scroll:
        // one still running when the next key comes carries the list, and
        // the message that key focused, away again.
        event.preventDefault();
        this.scroller.scrollTop = step === 1 ? 0 : this.scroller.scrollHeight;
        const there = this.drawnFrom(index, step);
        if (there && there.index === index)
          there.target.focus({ preventScroll: true });
        else this.pending = { id: ids[index]!, step };
        return;
      }
    }
  }

  /** How many rows are in view as a whole; at least one, so that a screen
   *  always moves. */
  private rowsInView(): number {
    const view = this.scroller.getBoundingClientRect();
    const whole = this.boxes().filter(({ box }) => {
      const rect = box.getBoundingClientRect();
      return rect.top >= view.top - 1 && rect.bottom <= view.bottom + 1;
    });
    return Math.max(1, whole.length);
  }

  /** `rows` messages up or down, at most to the list's end. At the end the
   *  key scrolls the list as before. */
  private move(
    event: KeyboardEvent<HTMLElement>,
    box: HTMLElement,
    step: 1 | -1,
    rows: number,
  ): void {
    const index = Number(box.dataset.index);
    const ids = this.ids();
    const to = Math.min(Math.max(index + step * rows, 0), ids.length - 1);
    if (to === index) return;
    const next = this.drawnFrom(to, step);
    if (next) {
      event.preventDefault();
      this.focusRow(next.target);
      return;
    }
    // Not drawn yet: there first.
    event.preventDefault();
    this.pending = { id: ids[to]!, step };
    this.scrollToIndex(to);
  }
}

/** The message list's roving Tab stop and keys: spread the result on the
 *  list's scroller. `contentRef` holds the rows' boxes. */
export function useMessageListKeys({
  scrollRef,
  contentRef,
  ids,
  scrollToIndex,
}: {
  scrollRef: RefObject<HTMLElement | null>;
  contentRef: RefObject<HTMLElement | null>;
  ids: () => readonly string[];
  scrollToIndex: (index: number) => void;
}) {
  const list = useRef<MessageListStop | null>(null);
  const latest = useRef({ ids, scrollToIndex });
  useLayoutEffect(() => {
    latest.current = { ids, scrollToIndex };
  });
  useLayoutEffect(() => {
    const content = contentRef.current,
      scroller = scrollRef.current;
    if (!content || !scroller) return;
    const stop = new MessageListStop(
      content,
      scroller,
      () => latest.current.ids(),
      (index) => latest.current.scrollToIndex(index),
    );
    list.current = stop;
    return () => {
      stop.disconnect();
      list.current = null;
    };
  }, [contentRef, scrollRef]);
  return {
    onKeyDown: (event: KeyboardEvent<HTMLElement>) =>
      list.current?.keyDown(event),
    onFocus: (event: FocusEvent<HTMLElement>) => list.current?.focusIn(event),
    onBlur: (event: FocusEvent<HTMLElement>) => list.current?.focusOut(event),
  };
}
