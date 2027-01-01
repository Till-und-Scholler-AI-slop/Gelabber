import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type ReactElement,
} from "react";
import { flushSync } from "react-dom";
import { describe, expect, it, vi } from "vitest";
import { render } from "vitest-browser-react";

import type { ReadMark } from "../messages/pages.ts";
import type { Message } from "../messages/types.ts";
import { useMessageScroll } from "./useMessageScroll.ts";

const message = (i: number) =>
  ({ id: `m${i}`, created_order: i }) as unknown as Message;
const messages = Array.from({ length: 60 }, (_, i) => message(i));

// Stable callbacks, as MessagePane's (state setters, useCallback): new ones
// on each render would re-run the hook's layout effects, which record the
// position again, and hide the race these tests are about.
const nothing = () => {};
const rowSize = () => 40;
// What the hook last said about being at the newest row.
const state = { atLatest: null as boolean | null };
const onAtLatest = (value: boolean) => {
  state.atLatest = value;
};
// Grows one row by `by` px: the virtual list measures it again.
let growRow: (index: number, by: number) => void = nothing;
// Changes the rows (a delete, a new message), committed at once.
let setRows: (change: (rows: Message[]) => Message[]) => void = nothing;
// Delivers the older page the list asked for, if it asked.
let releaseOlder: (() => void) | null = null;
// How often the list asked for the older page.
let asks = 0;
// Starts or ends a read of the history: the loaded pages read again.
let setReading: (value: boolean) => void = nothing;
// Whether the virtual list takes the list as scrolling.
let scrolling = () => false;
// Called before a row grows or shrinks because the reader pressed a control
// in it, as a text attachment's "Einklappen".
let keepPlace: (control: Element, grows: boolean) => void = nothing;

// The rows in the order they were drawn anew, by message id.
let drawn: string[] = [];
function Drawn({ id }: { id: string }) {
  useEffect(() => void drawn.push(id), [id]);
  return null;
}
const redrawn = () => drawn.filter((id, i) => drawn.indexOf(id) !== i);

// The message list's scrolling with plain 40 px rows. The spacer below the
// rows, inside the observed content, stands for a row that grew (a picture
// that loaded): it changes the list's height at once. `older` is a page of
// older history, prepended once the test releases it after the list asked
// for it, whose rows are 200 px tall: larger than their estimate, as rows
// with pictures or long text.
function List({
  newAfter = null,
  older = [],
  start = messages,
  height = 40,
}: {
  newAfter?: ReadMark | null;
  older?: Message[];
  start?: Message[];
  /** Of every row; estimated are 40 px. */
  height?: number;
}) {
  const [spacer, setSpacer] = useState(0);
  const [grown, setGrown] = useState<Record<number, number>>({});
  const [items, setItems] = useState(start);
  const [olderLeft, setOlderLeft] = useState(older);
  const [reading, setReadingNow] = useState(false);
  const loadOlder = useCallback(() => {
    asks++;
    releaseOlder = () =>
      flushSync(() => {
        setItems((rows) => [...olderLeft, ...rows]);
        setOlderLeft([]);
      });
  }, [olderLeft]);
  useEffect(() => {
    growRow = (index, by) =>
      flushSync(() =>
        setGrown((rows) => ({ ...rows, [index]: (rows[index] ?? 0) + by })),
      );
    setRows = (change) => flushSync(() => setItems(change));
    setReading = (value) => flushSync(() => setReadingNow(value));
  }, []);
  const scroll = useMessageScroll({
    active: true,
    items,
    newAfter,
    hasOlder: olderLeft.length > 0,
    loadingOlder: false,
    reading,
    onLoadOlder: loadOlder,
    ready: items.length > 0,
    loadError: null,
    onAtLatest,
    latestRequest: 0,
    focusRequest: null,
    unreadJump: 0,
    onOpened: nothing,
    estimateSize: rowSize,
  });
  const { scrollRef, contentRef, virtualizer, handlers } = scroll;
  useEffect(() => {
    scrolling = () => virtualizer.isScrolling;
    keepPlace = scroll.keepPlace;
  }, [virtualizer, scroll.keepPlace]);
  return (
    <div
      ref={scrollRef}
      role="log"
      data-grow={spacer}
      {...handlers}
      style={{ height: 300, overflowY: "auto", overflowAnchor: "none" }}
      onClick={() => flushSync(() => setSpacer((value) => value + 120))}
    >
      <div
        ref={contentRef}
        style={{
          height: virtualizer.getTotalSize() + spacer,
          position: "relative",
        }}
      >
        {virtualizer.getVirtualItems().map((row) => (
          <div
            key={row.key}
            data-index={row.index}
            ref={virtualizer.measureElement}
            style={{
              position: "absolute",
              top: row.start,
              height:
                (older.includes(items[row.index]!) ? 200 : height) +
                (grown[row.index] ?? 0),
            }}
          >
            <Drawn id={items[row.index]!.id} />
          </div>
        ))}
      </div>
    </div>
  );
}

const frame = () => new Promise(requestAnimationFrame);
// Out of an animation frame callback: a scroll written there has its event
// after that frame's ResizeObserver, unlike a reader's or a task's scroll,
// whose event comes first in the next frame.
const task = () =>
  new Promise<void>((resolve) => {
    const channel = new MessageChannel();
    channel.port1.onmessage = () => resolve();
    channel.port2.postMessage(0);
  });
const settled = async () => {
  for (let i = 0; i < 4; i++) await frame();
};
const gap = (el: HTMLElement) =>
  el.scrollHeight - el.scrollTop - el.clientHeight;

async function mount() {
  state.atLatest = null;
  const screen = await render(<List />);
  const list = screen.container.querySelector<HTMLElement>('[role="log"]')!;
  await expect.poll(() => state.atLatest).toBe(true);
  return { state, list };
}

/** The list grows (the spacer) and moves to `top` in one go, before the
 * scroll event: what a row measured during a scroll looks like to it. */
const growAndMove = (list: HTMLElement, top: (el: HTMLElement) => number) => {
  list.click();
  list.scrollTop = top(list);
};

describe("message list: where it stands after a scroll during a size change", () => {
  it("knows it is at its end after a scripted move down to it (GEL-456)", async () => {
    const { state, list } = await mount();
    list.scrollTop = 0;
    await expect.poll(() => state.atLatest).toBe(false);
    growAndMove(list, (el) => el.scrollHeight);
    await settled();
    expect(gap(list)).toBeLessThanOrEqual(1);
    expect(state.atLatest).toBe(true);
  });

  it("stays where a scripted move up put it, and the next growth does not pull it back (GEL-461)", async () => {
    const { state, list } = await mount();
    growAndMove(list, (el) => el.scrollHeight - el.clientHeight - 400);
    await settled();
    list.click();
    await settled();
    expect(gap(list)).toBeGreaterThan(150);
    expect(state.atLatest).toBe(false);
  });

  it("takes a move with the scrollbar as the reader's: down near the end pins it", async () => {
    const { state, list } = await mount();
    list.scrollTop = 0;
    await expect.poll(() => state.atLatest).toBe(false);
    // A press on the list itself, not a row: its scrollbar.
    list.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
    growAndMove(list, (el) => el.scrollHeight - el.clientHeight - 60);
    await settled();
    window.dispatchEvent(new PointerEvent("pointerup", { bubbles: true }));
    await settled();
    // Pinned: the next growth keeps it at the end, and the newest is read.
    list.click();
    await settled();
    expect(gap(list)).toBeLessThanOrEqual(1);
    expect(state.atLatest).toBe(true);
  });

  it("does not take a right press on the list as the scrollbar", async () => {
    const { state, list } = await mount();
    list.scrollTop = 0;
    await expect.poll(() => state.atLatest).toBe(false);
    list.dispatchEvent(
      new PointerEvent("pointerdown", { bubbles: true, button: 2 }),
    );
    // Near the end, not at it, while the list grew: not the reader's.
    growAndMove(list, (el) => el.scrollHeight - el.clientHeight - 60);
    await settled();
    list.click();
    await settled();
    expect(gap(list)).toBeGreaterThan(150);
    expect(state.atLatest).toBe(false);
  });

  it("ends the scrollbar press when the window loses focus", async () => {
    const { state, list } = await mount();
    list.scrollTop = 0;
    await expect.poll(() => state.atLatest).toBe(false);
    list.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
    // The context menu or another window took the release.
    window.dispatchEvent(new Event("blur"));
    growAndMove(list, (el) => el.scrollHeight - el.clientHeight - 60);
    await settled();
    list.click();
    await settled();
    expect(gap(list)).toBeGreaterThan(150);
    expect(state.atLatest).toBe(false);
  });

  it("counts a scrollbar move that comes five frames after the release, while the scroll goes on", async () => {
    const { state, list } = await mount();
    list.scrollTop = 1000;
    await expect.poll(() => state.atLatest).toBe(false);
    list.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
    window.dispatchEvent(new PointerEvent("pointerup", { bubbles: true }));
    // A track click's animation: a step each frame after the release.
    for (let step = 0; step < 4; step++) {
      await frame();
      await task();
      list.scrollTop += 10;
    }
    await frame();
    await task();
    growAndMove(list, (el) => el.scrollHeight - el.clientHeight - 60);
    await settled();
    list.click();
    await settled();
    expect(gap(list)).toBeLessThanOrEqual(1);
    expect(state.atLatest).toBe(true);
  });

  it("knows it is at its end when the position is recorded between a scripted move to it and its scroll event", async () => {
    const { state, list } = await mount();
    list.scrollTop = 0;
    await expect.poll(() => state.atLatest).toBe(false);
    // Written in an animation frame callback: that frame's ResizeObserver
    // records the position at the end before the scroll event, which then
    // sees no move.
    await new Promise<void>((resolve) =>
      requestAnimationFrame(() => {
        growAndMove(list, (el) => el.scrollHeight);
        resolve();
      }),
    );
    await settled();
    list.click();
    await settled();
    expect(gap(list)).toBeLessThanOrEqual(1);
    expect(state.atLatest).toBe(true);
  });
});

/** The reader moves a little above the end: the move unpins the list. */
async function above(list: HTMLElement, by: number) {
  list.scrollTop = list.scrollHeight - list.clientHeight - by;
  await expect.poll(() => state.atLatest).toBe(false);
  await settled();
  expect(gap(list)).toBe(by);
}

/** The visible list grows (the on-screen keyboard or the reply bar closes,
 * the window gets taller): no move of the reader's. */
const taller = (list: HTMLElement, by: number) => {
  list.style.height = `${list.clientHeight + by}px`;
};

describe("message list: where it stands after the visible list grew (GEL-464)", () => {
  it("is at its end once the list stands there, though the reader did not move", async () => {
    const { state, list } = await mount();
    await above(list, 60);
    // No scroll: the list's top stays, its end comes into view.
    taller(list, 60);
    await settled();
    expect(gap(list)).toBe(0);
    expect(state.atLatest).toBe(true);
    // Pinned: a new message keeps the list at its end.
    list.click();
    await settled();
    expect(gap(list)).toBeLessThanOrEqual(1);
    expect(state.atLatest).toBe(true);
  });

  it("is at its end when the browser clamps the list to it", async () => {
    const { state, list } = await mount();
    await above(list, 60);
    // Taller than the distance to the end: the browser moves the list up.
    taller(list, 100);
    await settled();
    expect(gap(list)).toBe(0);
    expect(state.atLatest).toBe(true);
    list.click();
    await settled();
    expect(gap(list)).toBeLessThanOrEqual(1);
    expect(state.atLatest).toBe(true);
  });

  it("keeps a reader who is still above the end in the history", async () => {
    const { state, list } = await mount();
    await above(list, 100);
    taller(list, 60);
    await settled();
    expect(gap(list)).toBe(40);
    expect(state.atLatest).toBe(false);
    list.click();
    await settled();
    expect(gap(list)).toBe(160);
    expect(state.atLatest).toBe(false);
  });

  it.each([
    ["grows to its end", 10],
    ["is clamped to its end", 60],
  ])("is at its end when a list a nudge above the end %s", async (_, by) => {
    const { state, list } = await mount();
    // Within AT_END of the end: the nudge up still unpins it (GEL-461).
    await above(list, 10);
    taller(list, by);
    await settled();
    expect(gap(list)).toBe(0);
    expect(state.atLatest).toBe(true);
    list.click();
    await settled();
    expect(gap(list)).toBeLessThanOrEqual(1);
    expect(state.atLatest).toBe(true);
  });
});

/** Input of the reader's that moves the list up, dispatched before its
 * scroll: a synthetic event scrolls nothing, like a wheel's or a key's
 * scroll that is still to come. */
const upInput: [string, (list: HTMLElement) => void][] = [
  [
    "a wheel",
    (list) =>
      list.dispatchEvent(
        new WheelEvent("wheel", { deltaY: -40, bubbles: true }),
      ),
  ],
  [
    "a key",
    (list) =>
      list.dispatchEvent(
        new KeyboardEvent("keydown", { key: "ArrowUp", bubbles: true }),
      ),
  ],
  [
    "a touch",
    (list) => {
      const touch = (clientY: number) =>
        new Touch({ identifier: 1, target: list, clientY });
      list.dispatchEvent(
        new TouchEvent("touchstart", { touches: [touch(100)], bubbles: true }),
      );
      list.dispatchEvent(
        new TouchEvent("touchmove", { touches: [touch(140)], bubbles: true }),
      );
    },
  ],
];

describe("message list: the reader's input while the list grows (GEL-464)", () => {
  it.each(upInput)(
    "leaves the end by %s up made before the list saw that it grew to it",
    async (_, input) => {
      const { state, list } = await mount();
      await above(list, 60);
      // In one task: the list grows to its end, and the reader moves up
      // before its ResizeObserver records that.
      taller(list, 60);
      input(list);
      expect(state.atLatest).toBe(false);
      await settled();
      // The end does not pull the list back from the reader.
      list.click();
      await settled();
      expect(gap(list)).toBe(120);
      expect(state.atLatest).toBe(false);
    },
  );
});

describe("message list: opening at the first unread row", () => {
  it("lets a reader leave the first row when it is the first unread one (GEL-122)", async () => {
    state.atLatest = null;
    // Read before every loaded row: the first unread row is the first row,
    // which cannot sit a third down the list.
    const screen = await render(<List newAfter={{ id: "gone", order: -1 }} />);
    const list = screen.container.querySelector<HTMLElement>('[role="log"]')!;
    await expect.poll(() => list.scrollHeight).toBeGreaterThan(2000);
    await settled();
    expect(list.scrollTop).toBe(0);
    expect(state.atLatest).toBe(false);
    // A move with the scrollbar into the history, then a row below that is
    // measured larger (a picture that loaded): the list stays where the
    // reader put it instead of going back to the first row.
    list.scrollTop = 600;
    await settled();
    expect(list.scrollTop).toBe(600);
    growRow(30, 100);
    await settled();
    expect(list.scrollTop).toBe(600);
  });
});

describe("message list: each row is drawn once as the list opens (GEL-1037)", () => {
  /** The rows drawn first, and any drawn again, once the list rests. */
  async function open(list: ReactElement, arrive = nothing) {
    state.atLatest = null;
    drawn = [];
    const screen = await render(list);
    const log = screen.container.querySelector<HTMLElement>('[role="log"]')!;
    arrive();
    await settled();
    await expect.poll(() => scrolling()).toBe(false);
    return log;
  }
  const ends = (list: HTMLElement) => {
    const box = list.getBoundingClientRect();
    const rows = [...list.querySelectorAll("[data-index]")].map((row) =>
      row.getBoundingClientRect(),
    );
    return {
      top: Math.min(...rows.map((row) => row.top)) - box.top,
      bottom: Math.max(...rows.map((row) => row.bottom)) - box.top,
    };
  };

  it.each([20, 40, 90])(
    "at the newest message, with rows of %i px",
    async (height) => {
      const list = await open(<List height={height} />);
      expect(gap(list)).toBe(0);
      expect(state.atLatest).toBe(true);
      expect(drawn).not.toContain("m0");
      expect(redrawn()).toEqual([]);
    },
  );

  it("where the messages arrive after the list", async () => {
    const list = await open(<List start={[]} />, () => setRows(() => messages));
    expect(gap(list)).toBe(0);
    expect(drawn).toContain("m59");
    expect(drawn).not.toContain("m0");
    expect(redrawn()).toEqual([]);
  });

  it("where all messages fit", async () => {
    await open(<List start={messages.slice(0, 3)} />);
    expect(drawn).toEqual(["m0", "m1", "m2"]);
    expect(state.atLatest).toBe(true);
  });

  it("where a message arrives as it opens", async () => {
    const list = await open(<List />, () => newMessage());
    expect(gap(list)).toBe(0);
    expect(redrawn()).toEqual([]);
  });

  // The list already stands at 0: no scroll event tells the virtual list.
  it("shows the first row where that is the first unread one and arrives late", async () => {
    const list = await open(
      <List start={[]} newAfter={{ id: "gone", order: -1 }} />,
      () => setRows(() => messages),
    );
    expect(list.scrollTop).toBe(0);
    expect(ends(list).top).toBe(0);
    expect(ends(list).bottom).toBeGreaterThanOrEqual(300);
  });

  it.each([40, 200])(
    "at the first of a few unread messages, without older ones, with rows of %i px (GEL-1068)",
    async (height) => {
      asks = 0;
      const list = await open(
        <List
          start={[]}
          newAfter={{ id: "m49", order: 49 }}
          older={[message(-1)]}
          height={height}
        />,
        () => setRows(() => messages),
      );
      const first = list.querySelector('[data-index="50"]')!;
      const top = first.getBoundingClientRect().top;
      expect(top - list.getBoundingClientRect().top).toBe(100);
      expect(asks).toBe(0);
      expect(drawn).not.toContain("m20");
    },
  );
});

/** The newest `count` messages are deleted (by their author, a moderator):
 * the list gets shorter below the reader. */
const deleteNewest = (count: number) =>
  setRows((rows) => rows.slice(0, -count));
/** A new message arrives below the newest one. */
const newMessage = () =>
  setRows((rows) => [...rows, message(rows.length + 1000)]);

describe("message list: where it stands after messages below were deleted (GEL-490)", () => {
  it("is at its end once deletions below clamp the list to it", async () => {
    const { state, list } = await mount();
    // 300 px above the end: the newest message is out of view.
    await above(list, 300);
    // 400 px of rows go: the row on top cannot stay where it was, and the
    // browser clamps the list to its end.
    deleteNewest(10);
    await settled();
    expect(gap(list)).toBe(0);
    expect(state.atLatest).toBe(true);
    // Pinned: a new message keeps the list at its end.
    newMessage();
    await settled();
    expect(gap(list)).toBeLessThanOrEqual(1);
    expect(state.atLatest).toBe(true);
  });

  it("keeps a reader whom the deletions leave above the end in the history", async () => {
    const { state, list } = await mount();
    await above(list, 600);
    const top = list.scrollTop;
    deleteNewest(5);
    await settled();
    // The row on top stays where it was; 200 px less below it.
    expect(list.scrollTop).toBe(top);
    expect(gap(list)).toBe(400);
    expect(state.atLatest).toBe(false);
    newMessage();
    await settled();
    expect(gap(list)).toBe(440);
    expect(state.atLatest).toBe(false);
  });
});

describe("message list: a reader's scroll up after deletions clamped the list (GEL-518)", () => {
  /** The reader is 300 px above the end, deletions below clamp the list to
   * its end, and the reader scrolls up 300 px again: a move that raises only
   * scroll events (a script's, a screen reader's). Row 35 of 50 is on top. */
  async function upAfterClamp() {
    const { state, list } = await mount();
    await above(list, 300);
    deleteNewest(10);
    await settled();
    expect(gap(list)).toBe(0);
    expect(state.atLatest).toBe(true);
    await above(list, 300);
    return { state, list };
  }

  it("keeps the reader's place when a new message arrives", async () => {
    const { state, list } = await upAfterClamp();
    newMessage();
    await settled();
    expect(gap(list)).toBe(340);
    expect(state.atLatest).toBe(false);
  });

  it("keeps the reader's place when a row below them is measured larger", async () => {
    const { state, list } = await upAfterClamp();
    const top = list.scrollTop;
    growRow(47, 100);
    await settled();
    expect(list.scrollTop).toBe(top);
    expect(gap(list)).toBe(400);
    expect(state.atLatest).toBe(false);
  });

  it("keeps the reader's place when a row above them is measured larger", async () => {
    const { state, list } = await upAfterClamp();
    growRow(30, 100);
    await settled();
    // The list moved with the row on top: 100 px more above it.
    const m35 = list.querySelector<HTMLElement>('[data-index="35"]');
    expect(m35!.offsetTop).toBe(1500);
    expect(list.scrollTop).toBe(1500);
    expect(gap(list)).toBe(300);
    expect(state.atLatest).toBe(false);
  });

  it.each(upInput)(
    "keeps the reader's place when %s up left the very end before the deletions",
    async (_, input) => {
      const { state, list } = await mount();
      // The input unpins the list; its scroll is still to come. So few
      // messages go that the row on top is not one of them, and the clamp
      // moves the list from its very end to its very end.
      input(list);
      expect(state.atLatest).toBe(false);
      deleteNewest(5);
      await settled();
      expect(gap(list)).toBe(0);
      // The reader is on the way up: the clamp does not take that back.
      expect(state.atLatest).toBe(false);
      await above(list, 300);
      newMessage();
      await settled();
      expect(gap(list)).toBe(340);
      expect(state.atLatest).toBe(false);
    },
  );

  it("keeps the reader's place after a row folded from below the view clamped the list", async () => {
    const { state, list } = await mount();
    growRow(55, 600);
    await settled();
    // Inside the tall row: what it is folded with is below the view.
    await above(list, 400);
    keepPlace(list.querySelector('[data-index="57"]')!, false);
    growRow(55, -600);
    await settled();
    expect(gap(list)).toBe(0);
    expect(state.atLatest).toBe(true);
    await above(list, 300);
    newMessage();
    await settled();
    expect(gap(list)).toBe(340);
    expect(state.atLatest).toBe(false);
  });

  it("holds the row on top while rows added above are laid out, though the browser clamps the list meanwhile", async () => {
    state.atLatest = null;
    const older = Array.from({ length: 20 }, (_, i) => message(i - 20));
    const screen = await render(<List older={older} />);
    const list = screen.container.querySelector<HTMLElement>('[role="log"]')!;
    await expect.poll(() => state.atLatest).toBe(true);
    setRows((rows) => rows.slice(0, 10));
    await settled();
    // At rest, rows are measured as they are committed, before the list's
    // height follows.
    await expect.poll(scrolling).toBe(false);
    upInput[0]![1](list);
    // 20 rows the list did not ask for come above, as where the server's
    // page reaches further back than the rows this device kept. Each is
    // 200 px tall instead of the estimated 40.
    setRows((rows) => [...older, ...rows]);
    await settled();
    // m2 was on top, its first 20 px out of view.
    const m2 = list.querySelector<HTMLElement>('[data-index="22"]');
    expect(m2!.offsetTop - list.scrollTop).toBe(-20);
    expect(gap(list)).toBe(0);
  });
});

/** Mounts the list with an older page of `count` rows to load, scrolls up
 * to the first row and waits until the list asked for that page and the
 * scroll came to rest. */
async function mountAtOldest(count: number) {
  state.atLatest = null;
  releaseOlder = null;
  const older = Array.from({ length: count }, (_, i) => message(i - count));
  const screen = await render(<List older={older} />);
  const list = screen.container.querySelector<HTMLElement>('[role="log"]')!;
  await expect.poll(() => state.atLatest).toBe(true);
  await settled();
  // Up to the first row: the list asks for the older page. From a task, as a
  // reader's scroll: one written in the frame that settled() ends in is undone
  // if the list changes size in that frame, and the page is never asked for.
  await task();
  list.scrollTop = 0;
  await expect.poll(() => releaseOlder).not.toBeNull();
  await expect.poll(scrolling).toBe(false);
  return list;
}

describe("message list: an older page above the reader", () => {
  it("is not at its end where the browser clamps the list while the page is laid out", async () => {
    const list = await mountAtOldest(20);
    // The page arrives after the scroll came to rest, so its rows are
    // measured as they are committed: taller than estimated, before the
    // list's height follows. For a moment the browser clamps the held
    // position to the list's end.
    releaseOlder!();
    await settled();
    // The list is as far from its end as before, and the row that was on
    // top, m0, is still on top, below the older page.
    expect(state.atLatest).toBe(false);
    expect(gap(list)).toBe(60 * 40 - 300);
    const m0 = list.querySelector<HTMLElement>('[data-index="20"]');
    expect(m0?.offsetTop).toBe(list.scrollTop);
  });

  it("is at its end once deletions below clamp the list to it, while it holds the row above the page", async () => {
    const list = await mountAtOldest(20);
    releaseOlder!();
    await settled();
    expect(state.atLatest).toBe(false);
    // The list still keeps m0 on top (the reader did not move), and all but
    // the five oldest of the 60 messages are deleted: 200 px below m0's
    // top, less than the list's height. The browser clamps the list to its
    // end, which the laid-out page no longer moves.
    deleteNewest(55);
    await settled();
    expect(gap(list)).toBe(0);
    expect(state.atLatest).toBe(true);
    // Pinned: a new message keeps the list at its end.
    newMessage();
    await settled();
    expect(gap(list)).toBeLessThanOrEqual(1);
    expect(state.atLatest).toBe(true);
  });
});

describe("message list: a move to the oldest row as an earlier scroll comes to rest", () => {
  it("asks for the older page when the virtual list sees the move before its scroll event", async () => {
    state.atLatest = null;
    releaseOlder = null;
    const screen = await render(<List older={[message(-1)]} />);
    const list = screen.container.querySelector<HTMLElement>('[role="log"]')!;
    await expect.poll(() => state.atLatest).toBe(true);
    await settled();
    await expect.poll(() => scrolling()).toBe(false);
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    try {
      // A scroll near the end, which the virtual list takes as ended 150 ms
      // after its event.
      list.scrollTop -= 1;
      await expect.poll(() => scrolling()).toBe(true);
      list.scrollTop = list.scrollHeight;
      await settled();
      expect(state.atLatest).toBe(true);
      expect(releaseOlder).toBeNull();
      // In one task: the list moves to its first row, and those 150 ms are
      // over. The virtual list reads the new position there and renders the
      // first rows while the move's own event is still to come.
      list.scrollTop = 0;
      flushSync(() => vi.advanceTimersByTime(150));
      expect(scrolling()).toBe(false);
      await expect.poll(() => releaseOlder).not.toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("message list: a read of the history while it asks for an older page (GEL-507)", () => {
  it("asks again once the read that cancelled its request ended", async () => {
    await mountAtOldest(20);
    const asked = asks;
    expect(asked).toBeGreaterThan(0);
    // The loaded pages are read again (a gap) in the task that asked for
    // the older page, which cancels that request before a render showed it
    // loading. The list waits for the read.
    setReading(true);
    await settled();
    expect(asks).toBe(asked);
    // Once it ended the list asks again, though the reader did not move.
    setReading(false);
    await expect.poll(() => asks).toBe(asked + 1);
  });
});

describe("message list: looking for the first unread row in older pages (GEL-878)", () => {
  const PAGE = 50;
  const PAGES = 25;
  /** Page 0 is loaded; the first row of page `n` is the oldest it has. */
  const firstOf = (page: number) => (PAGES - page) * PAGE;
  /** Read up to the row before the first one of `page`. */
  const unreadFrom = (page: number): ReadMark => ({
    id: `m${firstOf(page) - 1}`,
    order: firstOf(page) - 1,
  });
  let seek = { asks: 0, opened: 0, arrive: nothing, cancel: nothing };
  let layOutAgain = nothing;

  function Seeking({ newAfter }: { newAfter: ReadMark }) {
    const [pages, setPages] = useState(0);
    const [reading, setReading] = useState(false);
    const [height, setHeight] = useState(40);
    const [items, setItems] = useState(() =>
      Array.from({ length: PAGE }, (_, i) => message(firstOf(0) + i)),
    );
    // Asked for twice while it is on its way, a page is read once.
    const onItsWay = useRef(false);
    const onLoadOlder = useCallback(() => {
      if (onItsWay.current) return;
      onItsWay.current = true;
      seek.asks++;
      setReading(true);
    }, []);
    const onOpened = useCallback(() => {
      seek.opened++;
    }, []);
    useEffect(() => {
      seek.arrive = () => {
        onItsWay.current = false;
        flushSync(() => {
          const start = firstOf(pages + 1);
          setItems((rows) => [
            ...Array.from({ length: PAGE }, (_, i) => message(start + i)),
            ...rows,
          ]);
          setPages(pages + 1);
          setReading(false);
        });
      };
      // The loaded pages were read again instead, and are the same.
      seek.cancel = () => {
        onItsWay.current = false;
        flushSync(() => setReading(false));
      };
      layOutAgain = () => flushSync(() => setHeight((px) => px + 1));
    }, [pages]);
    const { scrollRef, contentRef, virtualizer, handlers } = useMessageScroll({
      active: true,
      items,
      newAfter,
      hasOlder: pages < PAGES,
      loadingOlder: reading,
      reading,
      onLoadOlder,
      ready: true,
      loadError: null,
      onAtLatest,
      latestRequest: 0,
      focusRequest: null,
      unreadJump: 0,
      onOpened,
      estimateSize: rowSize,
    });
    return (
      <div
        ref={scrollRef}
        role="log"
        {...handlers}
        style={{ height: 300, overflowY: "auto", overflowAnchor: "none" }}
      >
        <div
          ref={contentRef}
          style={{ height: virtualizer.getTotalSize(), position: "relative" }}
        >
          {virtualizer.getVirtualItems().map((row) => (
            <div
              key={row.key}
              data-index={row.index}
              data-id={items[row.index]!.id}
              ref={virtualizer.measureElement}
              style={{ position: "absolute", top: row.start, height }}
            >
              <Drawn id={items[row.index]!.id} />
            </div>
          ))}
        </div>
      </div>
    );
  }

  async function open(newAfter: ReadMark) {
    seek = { asks: 0, opened: 0, arrive: nothing, cancel: nothing };
    const screen = await render(<Seeking newAfter={newAfter} />);
    return screen.container.querySelector<HTMLElement>('[role="log"]')!;
  }
  /** The list asked for its `n`th page, and shows that it is read. */
  const asked = async (n: number) => {
    await expect.poll(() => seek.asks).toBe(n);
    await frame();
  };
  /** How far below the list's top a row is; null where it is not drawn. */
  const topOf = (list: HTMLElement, n: number) => {
    const row = list.querySelector(`[data-id="m${n}"]`);
    return row
      ? row.getBoundingClientRect().top - list.getBoundingClientRect().top
      : null;
  };

  it("finds it on the last page it may load, though a read again cancelled one", async () => {
    const list = await open(unreadFrom(10));
    for (let ask = 1; ask <= 11; ask++) {
      await asked(ask);
      expect(seek.opened).toBe(0);
      if (ask === 4) seek.cancel();
      else seek.arrive();
    }
    await settled();
    expect(seek.opened).toBe(1);
    // In the top third.
    expect(topOf(list, firstOf(10))).toBeGreaterThanOrEqual(0);
    expect(topOf(list, firstOf(10))).toBeLessThanOrEqual(100);
  });

  it("draws no row again for a page it only passes (GEL-1037)", async () => {
    drawn = [];
    const list = await open(unreadFrom(10));
    for (let ask = 1; ask <= 10; ask++) {
      await asked(ask);
      seek.arrive();
    }
    await settled();
    expect(topOf(list, firstOf(10))).toBeGreaterThanOrEqual(0);
    expect(redrawn()).toEqual([]);
  });

  it("waits for the last page when the rows are laid out again meanwhile", async () => {
    const list = await open(unreadFrom(10));
    for (let ask = 1; ask <= 9; ask++) {
      await asked(ask);
      seek.arrive();
    }
    await asked(10);
    layOutAgain();
    await settled();
    expect(seek.opened).toBe(0);
    seek.arrive();
    await settled();
    expect(seek.opened).toBe(1);
    expect(topOf(list, firstOf(10))).toBeGreaterThanOrEqual(0);
    expect(topOf(list, firstOf(10))).toBeLessThanOrEqual(100);
  });

  it("opens all the same when every page is cancelled", async () => {
    await open(unreadFrom(20));
    // Three are free, ten count.
    for (let ask = 1; ask <= 13; ask++) {
      await asked(ask);
      expect(seek.opened).toBe(0);
      seek.cancel();
    }
    await expect.poll(() => seek.opened).toBe(1);
  });
});
