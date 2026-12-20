import { describe, expect, it } from "vitest";

import { popoutOver } from "./popout.ts";
import { IDLE_VOICE, type VoiceState } from "./voiceStore.ts";

const live = { userId: "jonas", kind: "s", channelId: "sofa" } as const;
const camera = { userId: "jonas", kind: "v", channelId: "sofa" } as const;

/** In the call "sofa", where Jonas's camera and watched Live arrive. */
const call = (patch: Partial<VoiceState> = {}): VoiceState => ({
  ...IDLE_VOICE,
  status: "joined",
  connection: "connected",
  channelId: "sofa",
  sourceSubscriptions: { jonas: { s: true } },
  participants: { jonas: { pubs: ["a", "v", "s"] } },
  remote: { jonas: { v: {} as MediaStream, s: {} as MediaStream } },
  ...patch,
});

describe("when a picture's window closes by itself (GEL-238)", () => {
  it("stays while the picture is there", () => {
    expect(popoutOver(live, call(), false)).toBe(false);
    expect(popoutOver(camera, call(), false)).toBe(false);
  });

  it("goes with the call, also into another channel", () => {
    for (const picture of [live, camera]) {
      expect(popoutOver(picture, IDLE_VOICE, false)).toBe(true);
      expect(popoutOver(picture, call({ channelId: "kueche" }), false)).toBe(
        true,
      );
    }
  });

  it("goes when the Live is watched no more, which its end is too", () => {
    const stopped = call({ sourceSubscriptions: { jonas: { s: false } } });
    expect(popoutOver(live, stopped, false)).toBe(true);
    expect(popoutOver(camera, stopped, false)).toBe(false);
  });

  it("goes when the camera goes off or is hidden here", () => {
    const off = call({ participants: { jonas: { pubs: ["a"] } }, remote: {} });
    expect(popoutOver(camera, off, false)).toBe(true);
    expect(popoutOver(camera, call(), true)).toBe(true);
    expect(popoutOver(live, call(), true)).toBe(false);
  });

  it("outlives a reconnect, which forgets the people and their streams", () => {
    const back = call({
      connection: "reconnecting",
      participants: {},
      remote: {},
    });
    expect(popoutOver(live, back, false)).toBe(false);
    expect(popoutOver(camera, back, false)).toBe(false);
    // The gateway alone came back: the picture still arrives.
    expect(popoutOver(camera, call({ participants: {} }), false)).toBe(false);
  });
});
