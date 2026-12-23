// What became of the people a call rings (GEL-322), as `cs` frames say it.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  applyCallStatus,
  forgetLeftCallRing,
  useCallRing,
} from "./callRing.ts";
import { IDLE_VOICE, useVoice } from "./voiceStore.ts";

const status = (left: unknown, people: unknown, c = "g1") => ({
  op: "cs" as const,
  c,
  left: left as number,
  people: people as Record<string, string>,
});
const call = () => useCallRing.getState().call;
const inCall = (id: string) =>
  useVoice.setState(
    { ...IDLE_VOICE, status: "joined", serverId: id, channelId: id },
    true,
  );

beforeEach(() => {
  vi.useFakeTimers();
  inCall("g1");
});
afterEach(() => {
  vi.useRealTimers();
  useVoice.setState({ ...IDLE_VOICE }, true);
  forgetLeftCallRing();
});

describe("the ring of the own call", () => {
  it("rings for as long as the server says, also after a later answer", () => {
    applyCallStatus(status(30_000, { mia: "ringing", max: "limited" }));
    expect(call()).toMatchObject({
      ringing: true,
      people: { mia: "ringing", max: "limited" },
    });
    vi.advanceTimersByTime(20_000);
    applyCallStatus(status(10_000, { mia: "declined", max: "limited" }));
    vi.advanceTimersByTime(9_999);
    expect(call()).toMatchObject({
      ringing: true,
      people: { mia: "declined" },
    });
    vi.advanceTimersByTime(1);
    expect(call()?.ringing).toBe(false);
  });

  it("leaves a malformed frame, and one about another call, alone", () => {
    applyCallStatus(status(30_000, { mia: "ringing" }));
    const before = call();
    applyCallStatus(status("soon", { mia: "declined" }));
    applyCallStatus(status(0, null));
    applyCallStatus(status(0, { mia: "declined" }, "g2"));
    expect(call()).toBe(before);
  });

  it("is forgotten with the call", () => {
    applyCallStatus(status(30_000, { mia: "ringing" }));
    forgetLeftCallRing();
    expect(call()).not.toBeNull();
    inCall("g2");
    forgetLeftCallRing();
    expect(call()).toBeNull();
    // Its time is over too, and changes nothing.
    vi.advanceTimersByTime(30_000);
    expect(call()).toBeNull();
  });
});
