import { describe, expect, it, vi } from "vitest";

import {
  createLongPress,
  fitGrid,
  focusOf,
  focusRects,
  fullscreenMutes,
  fullscreenRoute,
  kinoKey,
  kinoRects,
  LONG_PRESS_MS,
  panFor,
  peopleStageFits,
  personTile,
  rasterOrder,
  rasterRects,
  ROOM_SEATS,
  roomRects,
  roomSeats,
  stagePeople,
  type StageKind,
} from "./stage.ts";

const tile = (id: string, kind: StageKind) => ({ id, kind });
const live = tile("mia-s", "live");
const screen = tile("lena-s", "live");
const camera = tile("rafi-v", "camera");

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

  it("spreads a grid over both sides, each row around the centre", () => {
    const pans = rasterRects(5, 1200, 600).map((rect) => panFor(rect, 1200));
    expect(pans).toEqual([-0.4, 0, 0.4, -0.2, 0.2]);
  });
});

describe("raster", () => {
  it("puts a pinned picture first, then the Lives, then the cameras", () => {
    expect(rasterOrder([live, screen], [camera], null)).toEqual([
      live,
      screen,
      camera,
    ]);
    expect(rasterOrder([live, screen], [camera], "rafi-v")).toEqual([
      camera,
      live,
      screen,
    ]);
    expect(rasterOrder([live], [camera], "gone-s")).toEqual([live, camera]);
  });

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

describe("raster rects", () => {
  it("centres the grid and a short last row", () => {
    expect(rasterRects(2, 944, 544)).toEqual([
      { x: 0, y: 39, width: 466, height: 466 },
      { x: 478, y: 39, width: 466, height: 466 },
    ]);
    // 2x2 with one tile in the last row, under the middle.
    const [, , last] = rasterRects(3, 944, 544);
    expect(last).toEqual({ x: 239, y: 278, width: 466, height: 266 });
  });

  it("is empty before the stage has a size", () => {
    expect(rasterRects(2, 0, 0)).toEqual([]);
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
    expect(roomRects(12, 900, 260)).toBeNull();
    expect(roomRects(24, 900, 400)).toBeNull();
  });
});

describe("people stage", () => {
  // The reference's stage: 1280x800 with the member list open.
  const W = 696;
  const H = 648;

  it("gives two people one column of wide tiles, avatars at most 96", () => {
    const rects = rasterRects(2, W, H);
    expect(rects).toEqual([
      { x: 66, y: 0, width: 565, height: 318 },
      { x: 66, y: 330, width: 565, height: 318 },
    ]);
    expect(personTile(318)).toEqual({ avatar: 96, small: false });
  });

  it("puts four people in two rows of two", () => {
    const rects = rasterRects(4, W, H);
    expect(rects.map(({ width, height }) => [width, height])).toEqual(
      Array(4).fill([342, 318]),
    );
    expect(rects[3]).toEqual({ x: 354, y: 330, width: 342, height: 318 });
  });

  it("makes 25 people small tiles in five rows of five", () => {
    const rects = rasterRects(25, W, H);
    expect(
      new Set(rects.map((rect) => `${rect.width}x${rect.height}`)),
    ).toEqual(new Set(["129x120"]));
    expect(new Set(rects.map((rect) => rect.y)).size).toBe(5);
    expect(personTile(120)).toEqual({ avatar: 41, small: true });
  });

  it("keeps the avatar between 36 and 96 and turns small under 180", () => {
    expect(personTile(60).avatar).toBe(36);
    expect(personTile(179)).toEqual({ avatar: 61, small: true });
    expect(personTile(180)).toEqual({ avatar: 61, small: false });
    expect(personTile(400).avatar).toBe(96);
  });

  it("gives a phone's stage up below 72 pixels a tile", () => {
    // A 390 wide phone: 25 people still fit, 60 do not.
    expect(peopleStageFits(rasterRects(25, 358, 600))).toBe(true);
    expect(peopleStageFits(rasterRects(60, 358, 600))).toBe(false);
    expect(peopleStageFits([{ x: 0, y: 0, width: 72, height: 72 }])).toBe(true);
    expect(peopleStageFits([{ x: 0, y: 0, width: 100, height: 71 }])).toBe(
      false,
    );
    expect(peopleStageFits([])).toBe(true);
  });
});

describe("fokus", () => {
  type Tile = { id: string; kind: StageKind; userId: string };
  const mine: Tile = { id: "me-s", kind: "live", userId: "me" };
  const theirs: Tile = { id: "mia-s", kind: "live", userId: "mia" };
  const face: Tile = { id: "kim-v", kind: "camera", userId: "kim" };

  it("fills the stage with the pinned picture, else someone else's Live", () => {
    expect(focusOf([mine, theirs], [face], "kim-v", "me")).toBe(face);
    expect(focusOf([mine, theirs], [face], null, "me")).toBe(theirs);
    expect(focusOf([mine], [face], null, "me")).toBe(mine);
    expect(focusOf([], [face], "gone-v", "me")).toBe(face);
    const own: Tile = { id: "me-v", kind: "camera", userId: "me" };
    expect(focusOf([], [own, face], null, "me")).toBe(face);
    expect(focusOf([], [own], null, "me")).toBe(own);
    expect(focusOf([], [], null, "me")).toBeNull();
  });

  it("puts a 16:9 picture over a row of 171x96 tiles", () => {
    // The stage of a 1280x800 window in Fokus: no chips under it.
    expect(focusRects(3, 944, 612)).toEqual({
      focus: { x: 24, y: 0, width: 896, height: 504 },
      strip: [
        { x: 206, y: 516, width: 171, height: 96 },
        { x: 387, y: 516, width: 171, height: 96 },
        { x: 568, y: 516, width: 171, height: 96 },
      ],
    });
  });

  it("gives a lone picture the whole stage and narrows a long row", () => {
    expect(focusRects(0, 944, 612)?.focus).toEqual({
      x: 0,
      y: 41,
      width: 944,
      height: 531,
    });
    const row = focusRects(8, 944, 612)!.strip;
    expect(row[0]).toEqual({ x: 1, y: 516, width: 109, height: 96 });
    expect(row[7]!.x + row[7]!.width).toBeLessThanOrEqual(944);
    expect(focusRects(2, 0, 0)).toBeNull();
  });
});

describe("kino", () => {
  it("fills a 1280x744 stage with 1280x720 and puts the others bottom right", () => {
    expect(kinoRects(["picture", "picture", "person"], 1280, 744)).toEqual({
      focus: { x: 0, y: 12, width: 1280, height: 720 },
      strip: [
        { x: 838, y: 630, width: 160, height: 90 },
        { x: 1006, y: 630, width: 160, height: 90 },
        { x: 1174, y: 630, width: 90, height: 90 },
      ],
    });
  });

  it("shrinks a row that would not fit, and has none without others", () => {
    const strip = kinoRects(Array(10).fill("picture"), 1280, 744)!.strip;
    expect(strip[0]!.x).toBe(16);
    expect(strip[9]!.x + strip[9]!.width).toBeLessThanOrEqual(1264);
    expect(kinoRects([], 1280, 744)?.strip).toEqual([]);
    expect(kinoRects([], 0, 744)).toBeNull();
  });

  const key = (key: string, extra: Partial<KeyboardEvent> = {}) => ({
    key,
    code: key.length === 1 ? `Key${key.toUpperCase()}` : key,
    ctrlKey: false,
    metaKey: false,
    altKey: false,
    shiftKey: false,
    repeat: false,
    defaultPrevented: false,
    ...extra,
  });

  it("toggles on K and leaves on Esc", () => {
    expect(kinoKey(key("k"), false, null)).toBe("toggle");
    expect(kinoKey(key("K", { code: "KeyK" }), true, null)).toBe("toggle");
    expect(kinoKey(key("Escape"), true, null)).toBe("leave");
    expect(kinoKey(key("Escape"), false, null)).toBeNull();
  });

  it("leaves the shell's chords, a held key, push-to-talk and handled keys alone", () => {
    expect(kinoKey(key("k", { ctrlKey: true }), false, null)).toBeNull();
    expect(kinoKey(key("k", { metaKey: true }), false, null)).toBeNull();
    expect(kinoKey(key("K", { shiftKey: true }), false, null)).toBeNull();
    expect(kinoKey(key("k", { repeat: true }), false, null)).toBeNull();
    expect(kinoKey(key("k"), false, "KeyK")).toBeNull();
    expect(
      kinoKey(key("Escape", { defaultPrevented: true }), true, null),
    ).toBeNull();
    expect(kinoKey(key("j"), false, null)).toBeNull();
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
