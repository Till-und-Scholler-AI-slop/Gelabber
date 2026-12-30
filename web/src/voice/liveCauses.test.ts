import { describe, expect, it } from "vitest";

import {
  followOwn,
  followWatched,
  hintOf,
  limitOf,
  NEW_LIVE,
  type LiveHint,
  type LiveWatch,
  type PictureReport,
} from "./liveCauses.ts";
import type { PictureStats, PictureStrain } from "./diagnostics.ts";
import { useMediaSettings, type MediaSettings } from "./settings.ts";

type Part = Partial<PictureStats & PictureStrain>;
function report(part: Part = {}): PictureReport {
  const {
    limitation = null,
    sourcePixels = 1920 * 1080,
    maxFps = 30,
    hardware = true,
    froze = false,
    loss = null,
    ...stats
  } = part;
  return {
    stats: {
      width: 1920,
      height: 1080,
      fps: 30,
      codec: "H264",
      bitrateBps: 4_000_000,
      ...stats,
    },
    strain: { limitation, sourcePixels, maxFps, hardware, froze, loss },
  };
}

/** A Live whose connection is read every two seconds. */
function live(
  side: "own" | "watched",
  settings: Partial<MediaSettings> = {},
) {
  let state: LiveWatch = NEW_LIVE;
  let now = 100_000;
  const chosen = { ...useMediaSettings.getInitialState(), ...settings };
  return {
    /** `part` in every report for so long; the hints seen, in order. */
    run(seconds: number, part: Part | ((tick: number) => Part)) {
      const seen: (LiveHint | null)[] = [];
      for (let tick = 0; tick * 2 < seconds; tick += 1) {
        const next = report(typeof part === "function" ? part(tick) : part);
        state =
          side === "own"
            ? followOwn(state, next, chosen, now)
            : followWatched(state, next, now);
        now += 2_000;
        if (seen.at(-1) !== hintOf(state) || seen.length === 0)
          seen.push(hintOf(state));
      }
      return seen;
    },
    get state() {
      return state;
    },
  };
}

const SLOW_LINE = { limitation: "bandwidth", width: 960, height: 540 } as const;

describe("the own Live", () => {
  it("names a cause after ten seconds and forgets it as long after it ended", () => {
    const f = live("own");
    expect(f.run(10, { limitation: "cpu" })).toEqual([null]);
    expect(f.run(2, { limitation: "cpu" })).toEqual(["cpu"]);
    expect(limitOf(f.state)).toBe("cpu");
    expect(f.run(10, {})).toEqual(["cpu"]);
    expect(f.run(2, {})).toEqual([null]);
    expect(limitOf(f.state)).toBeNull();
  });

  it("starts the ten seconds over after a break, on either side", () => {
    const f = live("own");
    for (let i = 0; i < 4; i += 1) {
      expect(f.run(8, { limitation: "cpu" })).toEqual([null]);
      expect(f.run(2, {})).toEqual([null]);
    }
    f.run(12, { limitation: "cpu" });
    for (let i = 0; i < 4; i += 1) {
      expect(f.run(8, {})).toEqual(["cpu"]);
      expect(f.run(2, { limitation: "cpu" })).toEqual(["cpu"]);
    }
  });

  it.each([
    { what: "smaller", part: SLOW_LINE, hint: "upload" },
    {
      what: "slower",
      part: { limitation: "bandwidth", fps: 12 } as const,
      hint: "upload",
    },
    {
      what: "neither, only rounded",
      part: { limitation: "bandwidth", height: 1072, fps: 24 } as const,
      hint: null,
    },
    { what: "smaller for no reason", part: { width: 960 }, hint: null },
    {
      what: "a small window",
      part: {
        limitation: "bandwidth",
        width: 640,
        height: 360,
        sourcePixels: 640 * 360,
      } as const,
      hint: null,
    },
  ])("blames the line for a picture that is $what: $hint", ({ part, hint }) => {
    expect(live("own").run(14, part).at(-1)).toBe(hint);
  });

  it.each([{ videoUploadLimit: 1_000_000 }, { economyMode: true }])(
    "says nothing of a limit the user set: %o",
    (settings) => {
      expect(live("own", settings).run(20, SLOW_LINE)).toEqual([null]);
    },
  );

  it("offers software once when the hardware encoder gave up", () => {
    const f = live("own");
    f.run(4, {});
    const software = { hardware: false };
    expect(f.run(12, software)).toEqual([null, "encoder"]);
    // Hardware again, and gone again: said once is enough.
    expect(f.run(12, {}).at(-1)).toBeNull();
    expect(f.run(20, software)).toEqual([null]);
  });

  it.each([
    { what: "it never ran in hardware", before: { hardware: false } },
    { what: "the codec changed", before: { codec: "AV1" } },
    { what: "the browser does not say", before: { hardware: null } },
    {
      what: "software was chosen",
      before: {},
      settings: { videoEncoder: "software" } as const,
    },
  ])("does not call the encoder broken when $what", ({ before, settings }) => {
    const f = live("own", settings);
    f.run(4, before);
    expect(f.run(20, { hardware: false })).toEqual([null]);
  });
});

describe("someone else's Live", () => {
  const bad = { froze: true, loss: 0.08 };

  it("blames the own connection only for freezes with loss", () => {
    expect(live("watched").run(20, { froze: true })).toEqual([null]);
    expect(live("watched").run(20, { loss: 0.08 })).toEqual([null]);
    expect(live("watched").run(20, { froze: true, loss: 0.01 })).toEqual([
      null,
    ]);
    expect(live("watched").run(12, bad)).toEqual([null, "download"]);
  });

  it("takes freezes that come in bursts as one", () => {
    // Every other report; the loss in those between.
    const f = live("watched");
    expect(
      f.run(16, (tick) => (tick % 2 ? { froze: true } : { loss: 0.05 })),
    ).toEqual([null, "download"]);
    expect(f.run(16, {})).toEqual(["download", null]);
  });

  it("shows one hint, the own connection first, and the next once it is closed", () => {
    const f = live("watched");
    expect(hintOf(f.state, { ownerLimit: "bw" })).toBe("ownerUpload");
    expect(hintOf(undefined, { ownerLimit: "cpu" })).toBe("ownerCpu");
    f.run(14, bad);
    expect(hintOf(f.state, { ownerLimit: "bw" })).toBe("download");
    const closed = new Set<LiveHint>(["download"]);
    expect(hintOf({ ...f.state, closed }, { ownerLimit: "bw" })).toBe(
      "ownerUpload",
    );
  });
});

it("puts the sound warning before the encoder, the device and the line", () => {
  const f = live("own");
  f.run(2, {});
  f.run(14, { ...SLOW_LINE, limitation: "cpu", hardware: false });
  const closed = new Set<LiveHint>();
  const next = () => hintOf({ ...f.state, closed }, { soundWarning: true });
  for (const hint of ["sound", "encoder", "cpu"] as const) {
    expect(next()).toBe(hint);
    closed.add(hint);
  }
  expect(next()).toBeNull();
});
