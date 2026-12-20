import { afterEach, describe, expect, it, vi } from "vitest";

import type { VoiceFlags } from "./roster.ts";
import { LiveViewers, VIEWER_SOUND_GAP_MS, watchersOf } from "./watchers.ts";

const in_ = (channelId: string): VoiceFlags => ({
  channelId,
  muted: false,
  deafened: false,
});

const occupancy: Record<string, VoiceFlags> = {
  jonas: in_("sofa"),
  lena: in_("sofa"),
  mira: in_("sofa"),
  tom: in_("sofa"),
  ute: in_("kueche"),
};

describe("watchersOf", () => {
  it("splits the channel's other occupants by the gateway's watches", () => {
    expect(
      watchersOf({
        owner: "jonas",
        channelId: "sofa",
        occupancy,
        // Ute watches from another channel and is not in this one.
        watches: { mira: ["jonas"], tom: ["anna"], ute: ["jonas"] },
      }),
    ).toEqual({ watching: ["mira"], notWatching: ["lena", "tom"] });
  });

  it("never lists the owner, even when the owner's set names them", () => {
    const { watching, notWatching } = watchersOf({
      owner: "jonas",
      channelId: "sofa",
      occupancy,
      watches: { jonas: ["jonas"] },
    });
    expect([...watching, ...notWatching]).not.toContain("jonas");
  });

  it("takes the own watch from sourceSubscriptions, not the echo", () => {
    const watches = { lena: [] as string[], mira: ["jonas"] };
    expect(
      watchersOf({
        owner: "jonas",
        channelId: "sofa",
        occupancy,
        watches,
        me: "lena",
        myWatches: { jonas: { s: true } },
      }).watching,
    ).toEqual(["lena", "mira"]);
    expect(
      watchersOf({
        owner: "jonas",
        channelId: "sofa",
        occupancy,
        watches: { lena: ["jonas"] },
        me: "lena",
        myWatches: { jonas: { s: false } },
      }).notWatching,
    ).toContain("lena");
    expect(
      watchersOf({
        owner: "jonas",
        channelId: "sofa",
        occupancy,
        watches: { lena: ["jonas"] },
        me: "lena",
      }).watching,
    ).toEqual([]);
  });
});

// The desktop app's tests are the same (desktop/call/src/logic.rs).
describe("LiveViewers", () => {
  afterEach(() => vi.useRealTimers());

  it("sounds a viewer who starts and one who stops, once each", () => {
    vi.useFakeTimers();
    const viewers = new LiveViewers();
    expect(viewers.note("mira", false, false)).toBeNull();
    expect(viewers.note("mira", true, false)).toBe("viewerJoin");
    vi.advanceTimersByTime(VIEWER_SOUND_GAP_MS);
    expect(viewers.note("mira", true, false)).toBeNull();
    expect(viewers.note("mira", false, false)).toBe("viewerLeave");
    vi.advanceTimersByTime(VIEWER_SOUND_GAP_MS);
    expect(viewers.note("mira", false, false)).toBeNull();
  });

  it("makes one sound of several within two seconds, the first", () => {
    vi.useFakeTimers();
    const viewers = new LiveViewers();
    expect(viewers.note("mira", true, false)).toBe("viewerJoin");
    expect(viewers.note("tom", true, false)).toBeNull();
    vi.advanceTimersByTime(VIEWER_SOUND_GAP_MS - 1);
    expect(viewers.note("mira", false, false)).toBeNull();
    vi.advanceTimersByTime(1);
    expect(viewers.note("tom", false, false)).toBe("viewerLeave");
  });

  it("takes a replay in without a sound", () => {
    const viewers = new LiveViewers();
    expect(viewers.note("mira", true, true)).toBeNull();
    // Known by the replay: no new viewer, and no gap either.
    expect(viewers.note("mira", true, false)).toBeNull();
    expect(viewers.note("mira", false, false)).toBe("viewerLeave");
  });

  it("starts over with the next Live", () => {
    const viewers = new LiveViewers();
    viewers.note("mira", true, true);
    viewers.clear();
    expect(viewers.note("mira", false, false)).toBeNull();
    expect(viewers.note("mira", true, false)).toBe("viewerJoin");
  });
});
