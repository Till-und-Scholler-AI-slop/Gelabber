// The landing page's scroll arithmetic (scrub.ts): where a scene stands for
// a scroll position, and how the played progress catches up with it.
import { describe, expect, it } from "vitest";

import { follow, SCROLL_LAG_MS, share } from "./scrub.ts";

describe("share", () => {
  it("is 0 before the span, 1 after it, and grows evenly between", () => {
    expect(share(100, 200, 600)).toBe(0);
    expect(share(200, 200, 600)).toBe(0);
    expect(share(300, 200, 600)).toBeCloseTo(0.25);
    expect(share(600, 200, 600)).toBe(1);
    expect(share(900, 200, 600)).toBe(1);
  });

  it("jumps from 0 to 1 for a span without length, as in a tall window", () => {
    expect(share(199, 200, 200)).toBe(0);
    expect(share(200, 200, 200)).toBe(1);
  });
});

describe("follow", () => {
  it("covers 63 % of the way in one time constant, whatever the frame rate", () => {
    const once = follow(0, 1, SCROLL_LAG_MS, SCROLL_LAG_MS);
    expect(once).toBeCloseTo(1 - Math.exp(-1));
    let stepped = 0;
    for (let i = 0; i < 12; i++)
      stepped = follow(stepped, 1, SCROLL_LAG_MS / 12, SCROLL_LAG_MS);
    expect(stepped).toBeCloseTo(once);
  });

  it("lands exactly on the target once it is close, so the loop can stop", () => {
    let value = 0.2;
    let frames = 0;
    while (value !== 0.8 && frames < 1000) {
      value = follow(value, 0.8, 16, SCROLL_LAG_MS);
      frames++;
    }
    expect(value).toBe(0.8);
    // About a second at 60 frames per second.
    expect(frames).toBeLessThan(70);
  });

  it("moves backwards as well as forwards", () => {
    expect(follow(1, 0, 60, SCROLL_LAG_MS)).toBeLessThan(1);
    expect(follow(1, 0, 60, SCROLL_LAG_MS)).toBeGreaterThan(0);
  });

  it("jumps to the target after a long pause, such as a hidden tab", () => {
    expect(follow(0, 1, 60_000, SCROLL_LAG_MS)).toBe(1);
  });
});
