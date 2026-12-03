import { describe, expect, it } from "vitest";

import {
  floatingLiveOf,
  floatingLives,
  nearestCorner,
  steppedLive,
} from "./floatingLive.ts";
import { IDLE_VOICE, type VoiceState } from "./voiceStore.ts";

const ME = "lena";
const stream = (id: string) => ({ id }) as unknown as MediaStream;

function call(patch: Partial<VoiceState>): VoiceState {
  return { ...IDLE_VOICE, status: "joined", ...patch };
}

// GEL-147: which Live the floating view shows.
describe("the Live in the floating view", () => {
  it("is a Live of someone else that plays here", () => {
    const jonas = stream("jonas");
    const lives = floatingLives(
      call({
        sourceSubscriptions: { jonas: { s: true }, mira: { s: false } },
        remote: { jonas: { s: jonas }, mira: {} },
      }),
      ME,
      ["mira", "jonas"],
    );
    // Mira is live too, but not watched: her picture does not arrive.
    expect(lives).toEqual([{ owner: "jonas", stream: jonas }]);
    expect(floatingLiveOf(lives, null)?.owner).toBe("jonas");
  });

  it("waits for a watched Live's first picture instead of skipping it", () => {
    const lives = floatingLives(
      call({ sourceSubscriptions: { jonas: { s: true } } }),
      ME,
      ["jonas"],
    );
    expect(lives).toEqual([{ owner: "jonas", stream: null }]);
  });

  it("is never the own Live: the call bar says it runs", () => {
    const lives = floatingLives(
      call({
        sharing: true,
        localScreen: stream("screen"),
        // The own Live, as the server lists it among the call's sources.
        sourceSubscriptions: { [ME]: { s: true } },
        remote: { [ME]: { s: stream("screen") } },
      }),
      ME,
      [ME],
    );
    expect(lives).toEqual([]);
  });

  it("puts whoever went live first in front", () => {
    const lives = floatingLives(
      call({
        sharing: true,
        localScreen: stream("screen"),
        sourceSubscriptions: { jonas: { s: true }, mira: { s: true } },
        remote: { jonas: { s: stream("jonas") }, mira: { s: stream("mira") } },
      }),
      ME,
      [ME, "mira", "jonas"],
    );
    expect(lives.map((live) => live.owner)).toEqual(["mira", "jonas"]);
    expect(floatingLiveOf(lives, null)?.owner).toBe("mira");
    // The picture pinned on the stage stays the one in view.
    expect(floatingLiveOf(lives, "jonas-s")?.owner).toBe("jonas");
    // A pinned camera is no Live: the first one stays.
    expect(floatingLiveOf(lives, "jonas-v")?.owner).toBe("mira");
    // The one the viewer stepped to in the view comes before the pin.
    expect(floatingLiveOf(lives, "jonas-s", "mira")?.owner).toBe("mira");
    // A step to a Live that ended falls back to the pin.
    expect(floatingLiveOf(lives, "jonas-s", "tom")?.owner).toBe("jonas");
  });

  it("is none outside a call or without a Live", () => {
    expect(
      floatingLives(
        { ...IDLE_VOICE, sourceSubscriptions: { jonas: { s: true } } },
        ME,
        [],
      ),
    ).toEqual([]);
    expect(floatingLiveOf(floatingLives(call({}), ME, []), null)).toBeNull();
  });
});

describe("the floating view's corner", () => {
  const bounds = { left: 300, top: 60, width: 800, height: 600 };

  it("is the one nearest to where the view was dropped", () => {
    expect(nearestCorner(320, 80, bounds)).toBe("top-left");
    expect(nearestCorner(1000, 80, bounds)).toBe("top-right");
    expect(nearestCorner(320, 600, bounds)).toBe("bottom-left");
    expect(nearestCorner(1000, 600, bounds)).toBe("bottom-right");
    // Left of the box's middle (700), although right of the window's.
    expect(nearestCorner(690, 600, bounds)).toBe("bottom-left");
  });
});

describe("the step between watched Lives", () => {
  const lives = ["mira", "jonas", "tom"].map((owner) => ({
    owner,
    stream: null,
  }));

  it("goes to the next or the previous one, round the end", () => {
    expect(steppedLive(lives, "mira", 1)).toBe("jonas");
    expect(steppedLive(lives, "tom", 1)).toBe("mira");
    expect(steppedLive(lives, "mira", -1)).toBe("tom");
    expect(steppedLive(lives, "jonas", -1)).toBe("mira");
  });

  it("has nowhere to go without a Live", () => {
    expect(steppedLive([], "mira", 1)).toBeNull();
  });
});
