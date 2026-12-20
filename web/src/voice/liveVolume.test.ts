import { afterEach, describe, expect, it, vi } from "vitest";

import { releaseUserScope } from "../auth/release.ts";
import {
  bindLiveVolumeAccount,
  effectiveLiveVolume,
  flushLiveVolumes,
  liveVolumeOf,
  resetLiveVolumesForTests,
  useLiveVolumes,
} from "./liveVolume.ts";
import {
  flushUserVolumes,
  resetUserVolumesForTests,
  useUserVolumes,
} from "./userVolume.ts";

function memoryStorage(initial: Record<string, string> = {}) {
  const items = new Map(Object.entries(initial));
  return {
    getItem: (key: string) => items.get(key) ?? null,
    setItem: (key: string, value: string) => void items.set(key, value),
    removeItem: (key: string) => void items.delete(key),
  };
}

afterEach(() => {
  resetLiveVolumesForTests();
  resetUserVolumesForTests();
  vi.unstubAllGlobals();
});

describe("a Live's own volume", () => {
  it("multiplies Live-Ton, up to 400 %", () => {
    const live = (volume: number) => ({ volume, muted: false });
    expect(effectiveLiveVolume(0.5, live(1))).toBe(0.5);
    expect(effectiveLiveVolume(0.5, live(1.5))).toBe(0.75);
    expect(effectiveLiveVolume(3, live(2))).toBe(4);
    expect(effectiveLiveVolume(4, live(0))).toBe(0);
  });

  it("goes from 0 to 200 %, and a mute keeps it", () => {
    const { setVolume, setMuted } = useLiveVolumes.getState();
    setVolume("bob", 3);
    expect(liveVolumeOf("bob")).toEqual({ volume: 2, muted: false });
    setVolume("bob", -1);
    expect(liveVolumeOf("bob")).toEqual({ volume: 0, muted: false });
    setVolume("bob", 0.6);
    setMuted("bob", true);
    expect(liveVolumeOf("bob")).toEqual({ volume: 0.6, muted: true });
    setMuted("bob", false);
    expect(liveVolumeOf("bob")).toEqual({ volume: 0.6, muted: false });
    expect(liveVolumeOf("cara")).toEqual({ volume: 1, muted: false });
  });

  it("is remembered per streamer and own account, and a person's reset leaves it alone", () => {
    vi.stubGlobal("localStorage", memoryStorage());
    releaseUserScope("me");
    useLiveVolumes.getState().setVolume("bob", 1.4);
    useLiveVolumes.getState().setMuted("cara", true);
    useUserVolumes.getState().setVolume("bob", 0.3);
    useUserVolumes.getState().reset("bob");

    releaseUserScope("other");
    expect(liveVolumeOf("bob")).toEqual({ volume: 1, muted: false });
    releaseUserScope("me");
    expect(liveVolumeOf("bob")).toEqual({ volume: 1.4, muted: false });
    expect(liveVolumeOf("cara")).toEqual({ volume: 1, muted: true });

    // A reload: nothing in memory, the account binds again.
    flushLiveVolumes();
    flushUserVolumes();
    resetLiveVolumesForTests();
    bindLiveVolumeAccount("me");
    expect(liveVolumeOf("bob")).toEqual({ volume: 1.4, muted: false });
  });

  it("drops stored levels it cannot read", () => {
    vi.stubGlobal(
      "localStorage",
      memoryStorage({
        "gelabber.live-volumes:me": JSON.stringify({
          bob: "loud",
          cara: { volume: 9, muted: "yes" },
          dora: { muted: true },
        }),
      }),
    );
    bindLiveVolumeAccount("me");
    expect(useLiveVolumes.getState().lives).toEqual({
      cara: { volume: 2, muted: false },
      dora: { volume: 1, muted: true },
    });
  });
});
