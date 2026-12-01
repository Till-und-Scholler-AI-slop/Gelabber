import { useEffect, useState } from "react";
import { flushSync } from "react-dom";
import { describe, expect, it } from "vitest";
import { render } from "vitest-browser-react";

import type { ReadMark } from "../messages/pages.ts";
import type { Message } from "../messages/types.ts";
import { useMessageScroll } from "./useMessageScroll.ts";

const messages = Array.from(
  { length: 60 },
  (_, i) => ({ id: `m${i}`, created_order: i }) as unknown as Message,
);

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

// The message list's scrolling with plain 40 px rows. The spacer below the
// rows, inside the observed content, stands for a row that grew (a picture
// that loaded): it changes the list's height at once.
function List({ newAfter = null }: { newAfter?: ReadMark | null }) {
  const [spacer, setSpacer] = useState(0);
  const [grown, setGrown] = useState<Record<number, number>>({});
  useEffect(() => {
    growRow = (index, by) =>
      flushSync(() =>
        setGrown((rows) => ({ ...rows, [index]: (rows[index] ?? 0) + by })),
      );
  }, []);
  const { scrollRef, contentRef, virtualizer, handlers } = useMessageScroll({
    active: true,
    items: messages,
    newAfter,
    hasOlder: false,
    loadingOlder: false,
    onLoadOlder: nothing,
    ready: true,
    loadError: null,
    onAtLatest,
    latestRequest: 0,
    focusRequest: null,
    unreadJump: 0,
    onOpened: nothing,
    estimateSize: rowSize,
  });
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
              height: 40 + (grown[row.index] ?? 0),
            }}
          />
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

  it("keeps a reader at the end there when the list grows without a move", async () => {
    const { state, list } = await mount();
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

  it("keeps a reader in the history there when a row above them is measured larger", async () => {
    const { state, list } = await mount();
    list.scrollTop = 1000;
    await expect.poll(() => state.atLatest).toBe(false);
    await settled();
    const before = gap(list);
    growRow(2, 100);
    await settled();
    expect(gap(list)).toBe(before);
    expect(state.atLatest).toBe(false);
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
