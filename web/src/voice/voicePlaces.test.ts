import { afterEach, describe, expect, it } from "vitest";

import { IDLE_VOICE, useVoice } from "./voiceStore.ts";
import { keepVoicePlaces, placeVoices, useVoicePlaces } from "./voicePlaces.ts";

const pans = () => useVoicePlaces.getState().pans;

afterEach(() => keepVoicePlaces([]));

describe("the voices' places (GEL-194)", () => {
  it("takes the open stage's places, and puts people without a tile in the centre", () => {
    placeVoices(["mia", "ben", "kim"], { mia: -0.3, ben: 0.3 });
    expect(pans()).toEqual({ mia: -0.3, ben: 0.3 });
    placeVoices(["mia", "ben", "kim"], { mia: -0.4, kim: 0.4 });
    expect(pans()).toEqual({ mia: -0.4, kim: 0.4 });
  });

  it("keeps the last places while people come and go off the call's page", () => {
    placeVoices(["mia", "ben", "kim"], { mia: -0.3, ben: 0.3, kim: 0.1 });
    keepVoicePlaces(["mia", "ben"]);
    expect(pans()).toEqual({ mia: -0.3, ben: 0.3 });
    // Back while the stage is closed: from the centre, like anyone new.
    keepVoicePlaces(["mia", "ben", "kim"]);
    expect(pans()).toEqual({ mia: -0.3, ben: 0.3 });
  });

  it("plays a single other person from the centre", () => {
    placeVoices(["mia"], { mia: -0.3 });
    expect(pans()).toEqual({});
    placeVoices(["mia", "ben"], { mia: -0.3, ben: 0.3 });
    keepVoicePlaces(["mia"]);
    expect(pans()).toEqual({});
  });

  it("tells nobody when nothing moved", () => {
    placeVoices(["mia", "ben"], { mia: -0.3, ben: 0.3 });
    const before = pans();
    placeVoices(["ben", "mia"], { ben: 0.3, mia: -0.3 });
    expect(pans()).toBe(before);
  });

  it("forgets the places when the call ends or moves", () => {
    const call = {
      ...IDLE_VOICE,
      status: "joined" as const,
      serverId: "a",
      channelId: "stage",
    };
    for (const next of [{ ...IDLE_VOICE }, { ...call, channelId: "sofa" }]) {
      useVoice.setState(call);
      placeVoices(["mia", "ben"], { mia: -0.3, ben: 0.3 });
      useVoice.setState(next);
      expect(pans()).toEqual({});
    }
    useVoice.setState({ ...IDLE_VOICE });
  });
});
