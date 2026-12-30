import { describe, expect, it, vi } from "vitest";

import {
  createLongPress,
  fitGrid,
  frontOf,
  fullscreenKey,
  fullscreenMutes,
  fullscreenRoute,
  LONG_PRESS_MS,
  panFor,
  ROOM_SEATS,
  roomRects,
  roomSeats,
  stagePeople,
} from "./stage.ts";

describe("the place of a voice (GEL-194)", () => {
  const at = (x: number, width = 100) => panFor({ x, width }, 1000);

  it("follows the middle of the tile from -0.6 at the left edge to 0.6 at the right", () => {
    expect(at(450)).toBe(0);
    expect(at(0)).toBe(-0.54);
    expect(at(900)).toBe(0.54);
    expect(at(200)).toBe(-0.3);
    expect(at(700)).toBe(0.3);
    expect(at(0, 0)).toBe(-0.6);
    expect(at(1000, 0)).toBe(0.6);
  });

  it("never goes past the edge, and is the centre on a stage without a size", () => {
    expect(at(-5000)).toBe(-0.6);
    expect(at(5000)).toBe(0.6);
    expect(panFor({ x: 10, width: 10 }, 0)).toBe(0);
  });
});

describe("tiles in a grid", () => {
  // The stage of a 1280x800 window with both sidebars, the member list
  // closed: 944 wide, 544 high under the facts and over the people.
  const W = 944;
  const H = 544;
  const shape = (count: number, width = W, height = H) => {
    const fit = fitGrid(count, width, height, 12);
    return fit && `${fit.columns}x${fit.rows} ${fit.width}x${fit.height}`;
  };

  it("gives one camera the stage, two side by side", () => {
    expect(shape(1)).toBe("1x1 944x544");
    // Square at most: the stage is taller than half its width.
    expect(shape(2)).toBe("2x1 466x466");
  });

  it("goes 2x2 for three and four, 3x2 for five and six", () => {
    expect(shape(3)).toBe("2x2 466x266");
    expect(shape(4)).toBe("2x2 466x266");
    expect(shape(5)).toBe("3x2 306x266");
    expect(shape(6)).toBe("3x2 306x266");
  });

  it("keeps a tile between square and 16:9", () => {
    // A wide, low stage: a 16:9 tile, not a letterbox.
    expect(shape(1, 1600, 300)).toBe("1x1 533x300");
    // A narrow, tall one: square, not a column.
    expect(shape(1, 300, 900)).toBe("1x1 300x300");
    // Two on a tall stage stack instead of going thin.
    expect(shape(2, 500, 900)).toBe("1x2 500x444");
  });

  it("has no grid without pictures or room", () => {
    expect(fitGrid(0, W, H, 12)).toBeNull();
    expect(fitGrid(2, 0, H, 12)).toBeNull();
    expect(fitGrid(2, W, Number.NaN, 12)).toBeNull();
    // Three tiles and their gaps do not fit in 10 pixels.
    expect(fitGrid(3, 10, 10, 12)).toBeNull();
  });
});

describe("room", () => {
  const people = (...seats: (number | undefined)[]) =>
    seats.map((seat, index) => ({ id: `p${index}`, seat }));
  const range = (count: number) => Array.from({ length: count }, (_, i) => i);

  it("has twelve seats, and a second row for the thirteenth person", () => {
    expect(roomSeats(people(2, 0))).toEqual([
      "p1",
      null,
      "p0",
      ...Array<null>(9).fill(null),
    ]);
    expect(roomSeats(people(...range(12)))).toHaveLength(12);
    expect(roomSeats(people(...range(13)))).toHaveLength(24);
    // Who sits in the second row keeps it while others leave.
    expect(roomSeats(people(17))?.[17]).toBe("p0");
  });

  it("is not there unless everyone has a seat of their own", () => {
    expect(roomSeats([])).toBeNull();
    expect(roomSeats(people(0, undefined))).toBeNull();
    expect(roomSeats(people(...range(24), undefined))).toBeNull();
    expect(roomSeats(people(3, 3))).toBeNull();
    expect(roomSeats(people(ROOM_SEATS))).toBeNull();
  });

  it("places the seats clockwise from the top around the table", () => {
    const { table, seats } = roomRects(12, 696, 648)!;
    expect(table).toEqual({ x: 125, y: 274, width: 446, height: 100 });
    expect(seats[0]).toEqual({ x: 302, y: 94, width: 92, height: 148 });
    expect(seats[2]).toEqual({ x: 502, y: 118, width: 92, height: 148 });
    expect(seats[3]).toEqual({ x: 602, y: 250, width: 92, height: 148 });
    expect(seats[6]).toEqual({ x: 302, y: 406, width: 92, height: 148 });
    expect(seats[9]).toEqual({ x: 2, y: 250, width: 92, height: 148 });
  });

  it("keeps the seats of both rows on the stage and apart", () => {
    for (const [width, height] of [
      [696, 648],
      [1600, 500],
      [640, 900],
    ] as const) {
      const { seats } = roomRects(ROOM_SEATS, width, height)!;
      expect(seats).toHaveLength(ROOM_SEATS);
      for (const [index, a] of seats.entries()) {
        expect(a.x).toBeGreaterThanOrEqual(0);
        expect(a.y).toBeGreaterThanOrEqual(0);
        expect(a.x + a.width).toBeLessThanOrEqual(width);
        expect(a.y + a.height).toBeLessThanOrEqual(height);
        for (const b of seats.slice(index + 1))
          expect(
            a.x + a.width <= b.x ||
              b.x + b.width <= a.x ||
              a.y + a.height <= b.y ||
              b.y + b.height <= a.y,
          ).toBe(true);
      }
    }
  });

  it("does not fit on a phone or a low stage", () => {
    expect(roomRects(12, 342, 600)).toBeNull();
    expect(roomRects(12, 900, 190)).toBeNull();
    expect(roomRects(24, 900, 320)).toBeNull();
  });
});

describe("the picture in front", () => {
  type Tile = { id: string; userId: string };
  const mine: Tile = { id: "me-s", userId: "me" };
  const theirs: Tile = { id: "mia-s", userId: "mia" };
  const face: Tile = { id: "kim-v", userId: "kim" };
  const front = (
    shares: Tile[],
    cameras: Tile[],
    choice: { pinned?: string; even?: boolean } = {},
  ) =>
    frontOf(shares, cameras, {
      pinned: null,
      even: false,
      me: "me",
      ...choice,
    });

  it("is the pinned one, else someone else's Live", () => {
    expect(front([mine, theirs], [face], { pinned: "kim-v" })).toBe(face);
    expect(front([mine, theirs], [face])).toBe(theirs);
    expect(front([mine, theirs], [face], { pinned: "gone-v" })).toBe(theirs);
  });

  it("is never a camera or the own Live by itself, and none with the same size for all", () => {
    expect(front([mine], [face])).toBeNull();
    expect(front([mine], [face], { pinned: "me-s" })).toBe(mine);
    expect(front([theirs], [face], { even: true })).toBeNull();
  });
});

describe("the key for full screen", () => {
  const press = (
    key: string,
    extra: Partial<KeyboardEvent> = {},
    pushToTalk: string | null = null,
  ) =>
    fullscreenKey(
      {
        key,
        code: `Key${key.toUpperCase()}`,
        ctrlKey: false,
        metaKey: false,
        altKey: false,
        shiftKey: false,
        repeat: false,
        defaultPrevented: false,
        ...extra,
      },
      pushToTalk,
    );

  it("is F, also with caps lock", () => {
    expect(press("f")).toBe(true);
    expect(press("F")).toBe(true);
    expect(press("k")).toBe(false);
  });

  it("leaves the shell's chords, a held key, push-to-talk and handled keys alone", () => {
    expect(press("f", { ctrlKey: true })).toBe(false);
    expect(press("f", { metaKey: true })).toBe(false);
    expect(press("F", { shiftKey: true })).toBe(false);
    expect(press("f", { repeat: true })).toBe(false);
    expect(press("f", { defaultPrevented: true })).toBe(false);
    expect(press("f", {}, "KeyF")).toBe(false);
  });
});

describe("the people without a camera tile", () => {
  const people = ["mia", "ben", "kim"];
  const live = (id: string) => id === "kim";

  it("are all there, until only people with a picture are asked for", () => {
    expect(stagePeople(people, live, false)).toEqual({
      shown: people,
      hidden: 0,
    });
    // Whoever is live has a picture.
    expect(stagePeople(people, live, true)).toEqual({
      shown: ["kim"],
      hidden: 2,
    });
  });
});

describe("the mute keys in full screen", () => {
  /** A key pressed in something that matches the selectors in `inside`. */
  const press = (key: string, inside: string[] = [], more = {}) =>
    fullscreenMutes({
      key,
      ctrlKey: false,
      metaKey: false,
      altKey: false,
      defaultPrevented: false,
      target: {
        closest: (selector: string) =>
          selector.split(", ").some((each) => inside.includes(each)) || null,
      } as unknown as EventTarget,
      ...more,
    });

  it("are M and Space, where neither types nor presses something", () => {
    expect(press("m")).toBe(true);
    expect(press("M")).toBe(true);
    expect(press(" ")).toBe(true);
    expect(press("k")).toBe(false);
    expect(press(" ", ["button"])).toBe(false);
    expect(press("m", ["button"])).toBe(true);
    expect(press("m", ["textarea"])).toBe(false);
    expect(press("m", [], { ctrlKey: true })).toBe(false);
    // A picture in full screen within the stage took it already.
    expect(press("m", [], { defaultPrevented: true })).toBe(false);
  });
});

describe("fullscreen route", () => {
  it("prefers the element where the page may go fullscreen", () => {
    expect(fullscreenRoute(true, { webkitEnterFullscreen() {} })).toBe(
      "element",
    );
  });

  it("uses the video's own player on an iPhone", () => {
    expect(fullscreenRoute(undefined, { webkitEnterFullscreen() {} })).toBe(
      "video",
    );
  });

  it("falls back to the large view where neither exists", () => {
    expect(fullscreenRoute(false, {})).toBe("viewer");
    // No video element at all.
    expect(fullscreenRoute(false, null)).toBe("viewer");
  });
});

describe("long press", () => {
  function setup() {
    let pending: (() => void) | null = null;
    const opened = vi.fn();
    const press = createLongPress(opened, {
      set: (run, ms) => {
        expect(ms).toBe(LONG_PRESS_MS);
        pending = run;
        return 1;
      },
      clear: () => {
        pending = null;
      },
    });
    return { press, opened, elapse: () => pending?.() };
  }
  const touch = { pointerType: "touch", clientX: 10, clientY: 10 };

  it("opens after holding a finger still, and the click after it does nothing", () => {
    const { press, opened, elapse } = setup();
    press.down(touch);
    elapse();
    expect(opened).toHaveBeenCalledOnce();
    expect(press.consumeClick()).toBe(true);
    expect(press.consumeClick()).toBe(false);
  });

  it("leaves a tap and a scroll alone", () => {
    const { press, opened, elapse } = setup();
    press.down(touch);
    press.up();
    elapse();
    press.down(touch);
    press.move({ clientX: 10, clientY: 40 });
    elapse();
    expect(opened).not.toHaveBeenCalled();
    expect(press.consumeClick()).toBe(false);
  });

  it("leaves the mouse to its right click", () => {
    const { press, opened, elapse } = setup();
    press.down({ ...touch, pointerType: "mouse" });
    elapse();
    expect(opened).not.toHaveBeenCalled();
  });
});
