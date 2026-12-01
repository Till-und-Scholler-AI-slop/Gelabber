import { describe, expect, it } from "vitest";
import { endDistance, reachesEnd, scrollEndIntent } from "./scrollPosition.ts";

const at = (top: number, height = 2600, viewport = 440) => ({
  top,
  height,
  viewport,
});

describe("message-list reading intent", () => {
  it("is at the end once a larger viewport brings the list to its end (GEL-464)", () => {
    const before = at(2100);
    const grown = at(2100, 2600, 500);
    expect(endDistance(before)).toBe(60);
    expect(endDistance(grown)).toBe(0);
    // The reader did not move, and the list stands at its end: it is there.
    expect(reachesEnd(before, grown)).toBe(true);
    // Clamped there by the browser (taller than the distance to the end).
    expect(reachesEnd(before, at(2000, 2600, 600))).toBe(true);
    // Pinned from then on: smaller again, it stays at the end.
    expect(scrollEndIntent(true, grown, at(2100))).toBe(true);
    // Still above the end after it grew: the reader keeps reading history.
    expect(reachesEnd(before, at(2100, 2600, 480))).toBe(false);
  });

  it("is at the end once a list a nudge above it comes to stand at its very end (GEL-464)", () => {
    // Unpinned 10 px above the end (GEL-461), then 10 px taller: at the end.
    expect(reachesEnd(at(2150), at(2150, 2600, 450))).toBe(true);
    // Clamped there by the browser, or at a fractional position.
    expect(reachesEnd(at(2150), at(2100, 2600, 500))).toBe(true);
    expect(reachesEnd(at(2150), at(2159.5))).toBe(true);
  });

  it("does not take a list that stays near its end, or has no height, as arriving there", () => {
    // A small move up from the end stays the reader's (GEL-461), and so
    // does a list still a little above the end after a size change.
    expect(reachesEnd(at(2160), at(2150))).toBe(false);
    expect(reachesEnd(at(2150), at(2150, 2600, 445))).toBe(false);
    // Already at its very end (rounded): no arrival.
    expect(reachesEnd(at(2159.5), at(2160))).toBe(false);
    // A hidden list (no visible height) stands nowhere.
    expect(reachesEnd(at(1000), at(0, 0, 0))).toBe(false);
    expect(reachesEnd(at(0, 0, 0), at(2160))).toBe(false);
    expect(reachesEnd(null, at(2160))).toBe(false);
  });

  it("keeps history intent during row measurements and content deletion", () => {
    expect(scrollEndIntent(false, at(1900), at(1800, 2240))).toBe(false);
    expect(scrollEndIntent(false, at(1900), at(2140, 2800))).toBe(false);
  });

  it("retains the pinned intent across viewport and content changes", () => {
    expect(scrollEndIntent(true, at(2160), at(2100, 2600, 500))).toBe(true);
    expect(scrollEndIntent(true, at(2160), at(2300, 2800))).toBe(true);
  });

  it("keeps a reader at the end when rows grow under them without a move", () => {
    expect(scrollEndIntent(true, at(2160), at(2160, 2800))).toBe(true);
  });

  it("knows the list is at its end after a move down to it, though its height changed (GEL-456)", () => {
    // From the top of the history to the end while rows were measured: the
    // newest is on screen and must count as read.
    expect(scrollEndIntent(false, at(500), at(2360, 2800))).toBe(true);
    // Short of the end it stays in the history, as during measurements.
    expect(scrollEndIntent(false, at(500), at(2300, 2800))).toBe(false);
    // To the end while the composer grew: 2 px left in that frame is the
    // end, as for "at latest" (within 16 px).
    expect(
      scrollEndIntent(
        false,
        { top: 0, height: 1203, viewport: 504 },
        { top: 699, height: 1203, viewport: 502 },
      ),
    ).toBe(true);
  });

  it("unpins a move up from the end that the layout cannot make, though the height changed (GEL-461)", () => {
    // Up from the end while a row grew, ending in the history: a clamp ends
    // at the end, and a row measured above a pinned list moves nothing.
    expect(scrollEndIntent(true, at(2160), at(1900, 2800))).toBe(false);
    // A clamp to the end keeps the reader there.
    expect(scrollEndIntent(true, at(2160), at(2100, 2600, 500))).toBe(true);
  });

  it("takes a move the reader made with the scrollbar as theirs, though the height changed", () => {
    // Down to near the end, not quite at it: pinned again, as with a wheel.
    expect(scrollEndIntent(false, at(1500), at(2300, 2800), true)).toBe(true);
    // Without the scrollbar that is a measurement, and stays in the history.
    expect(scrollEndIntent(false, at(1500), at(2300, 2800))).toBe(false);
  });

  it("unpins when scrolling up and repins only after scrolling down near end", () => {
    expect(scrollEndIntent(true, at(2160), at(2140))).toBe(false);
    expect(scrollEndIntent(false, at(1700), at(1900))).toBe(false);
    expect(scrollEndIntent(false, at(2000), at(2100))).toBe(true);
    expect(scrollEndIntent(false, at(2100), at(2100))).toBe(false);
    expect(scrollEndIntent(false, null, at(2160))).toBe(false);
  });
});
