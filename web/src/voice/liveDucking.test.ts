import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { duckStep, watchLiveDucking } from "./liveDucking.ts";
import { resetLiveVolumesForTests, useLiveVolumes } from "./liveVolume.ts";
import { resetVoiceRoster, useVoiceRoster } from "./roster.ts";
import { resetVoiceForTests, useVoice } from "./session.ts";
import { resetMediaSettingsForTests, useMediaSettings } from "./settings.ts";
import { useSpeakingStore } from "./speaking.ts";
import { resetUserVolumesForTests, useUserVolumes } from "./userVolume.ts";

// The own microphone's account, as the call names it.
vi.mock("./session.ts", async (original) => ({
  ...(await original<typeof import("./session.ts")>()),
  voiceMicrophones: () => ({ self: "me" }),
}));

describe("duckStep", () => {
  it("is 95 % of the way down after 50 ms and up after 600 ms", () => {
    expect(duckStep(0, -12, 50)).toBeCloseTo(-12 * 0.95, 1);
    expect(duckStep(-12, 0, 600)).toBeCloseTo(-12 * 0.05, 1);
    // A pause between two words brings back little.
    expect(duckStep(-12, 0, 100)).toBeLessThan(-7);
  });

  it("goes the same way in many steps as in one, and arrives", () => {
    let db = -12;
    for (let i = 0; i < 30; i++) db = duckStep(db, 0, 10);
    expect(db).toBeCloseTo(duckStep(-12, 0, 300), 6);
    for (let i = 0; i < 70; i++) db = duckStep(db, 0, 10);
    expect(db).toBe(0);
  });
});

describe("the Lives while someone speaks", () => {
  let stop = () => {};
  beforeEach(() => {
    vi.useFakeTimers();
    useVoice.setState({ status: "joined", serverId: "s", channelId: "c" });
    stop = watchLiveDucking();
  });
  afterEach(() => {
    stop();
    useSpeakingStore.setState({ call: null, users: {} });
    resetLiveVolumesForTests();
    resetUserVolumesForTests();
    resetMediaSettingsForTests();
    resetVoiceRoster();
    resetVoiceForTests();
    vi.useRealTimers();
  });
  const speaking = (...users: string[]) =>
    useSpeakingStore.setState({
      call: "s/c",
      users: Object.fromEntries(users.map((id) => [id, true])),
    });
  /** The Lives' level in dB once the fade has arrived. */
  const settled = () => {
    vi.advanceTimersByTime(1500);
    return Math.round(20 * Math.log10(useLiveVolumes.getState().ducking));
  };
  const on = () => useMediaSettings.getState().patch({ liveDucking: true });

  it("stay as they are unless the setting is on", () => {
    speaking("bob");
    expect(settled()).toBe(0);
    on();
    expect(settled()).toBe(-12);
  });

  it("go down by the chosen strength and come back", () => {
    on();
    for (const [liveDuckingStrength, db] of [
      ["light", -6],
      ["medium", -12],
      ["strong", -18],
    ] as const) {
      useMediaSettings.getState().patch({ liveDuckingStrength });
      speaking("bob");
      expect(settled(), liveDuckingStrength).toBe(db);
      speaking();
      expect(settled()).toBe(0);
    }
  });

  it("go down for the own voice only when that is chosen", () => {
    on();
    speaking("me");
    expect(settled()).toBe(0);
    useMediaSettings.getState().patch({ liveDuckingOwn: true });
    expect(settled()).toBe(-12);
  });

  it("ignore people this user does not hear", () => {
    on();
    useUserVolumes.getState().setMuted("bob", true);
    speaking("bob");
    expect(settled()).toBe(0);
    useUserVolumes.getState().setMuted("bob", false);
    expect(settled()).toBe(-12);
    useVoiceRoster.setState({
      byServer: { s: { bob: { channel_id: "c", modMuted: true } } },
    } as never);
    expect(settled()).toBe(0);
  });

  it("are left alone while deafened and after the call", () => {
    on();
    speaking("bob");
    expect(settled()).toBe(-12);
    useVoice.setState({ deafened: true });
    expect(settled()).toBe(0);
    useVoice.setState({ deafened: false });
    expect(settled()).toBe(-12);
    useSpeakingStore.setState({ call: null, users: {} });
    expect(settled()).toBe(0);
  });
});
