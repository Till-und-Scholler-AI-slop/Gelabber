import { describe, expect, it } from "vitest";

import {
  floatingLiveOf,
  floatingLives,
  nearestCorner,
  nextCorner,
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
    expect(lives).toEqual([{ owner: "jonas", own: false, stream: jonas }]);
    expect(floatingLiveOf(lives, null)?.owner).toBe("jonas");
  });

  it("waits for a watched Live's first picture instead of skipping it", () => {
    const lives = floatingLives(
      call({ sourceSubscriptions: { jonas: { s: true } } }),
      ME,
      ["jonas"],
    );
    expect(lives).toEqual([{ owner: "jonas", own: false, stream: null }]);
  });

  it("is the own Live as a preview when no other is watched", () => {
    const screen = stream("screen");
    const lives = floatingLives(
      call({ sharing: true, localScreen: screen }),
      ME,
      [ME],
    );
    expect(lives).toEqual([{ owner: ME, own: true, stream: screen }]);
  });

  it("puts whoever went live first in front, and the own Live last", () => {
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
    expect(lives.map((live) => live.owner)).toEqual(["mira", "jonas", ME]);
    expect(floatingLiveOf(lives, null)?.owner).toBe("mira");
    // The picture pinned on the stage stays the one in view.
    expect(floatingLiveOf(lives, "jonas-s")?.owner).toBe("jonas");
    expect(floatingLiveOf(lives, `${ME}-s`)?.own).toBe(true);
    // A pinned camera is no Live: the first one stays.
    expect(floatingLiveOf(lives, "jonas-v")?.owner).toBe("mira");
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

  it("goes round clockwise with the button", () => {
    expect(nextCorner("bottom-right")).toBe("bottom-left");
    expect(nextCorner("bottom-left")).toBe("top-left");
    expect(nextCorner("top-left")).toBe("top-right");
    expect(nextCorner("top-right")).toBe("bottom-right");
  });
});
