import { describe, expect, it } from "vitest";

import type { VoiceFlags } from "./roster.ts";
import { seatElsewhere } from "./seatElsewhere.ts";

const seat = (channelId: string): VoiceFlags => ({
  channelId,
  muted: false,
  deafened: false,
});

describe("the account's seat on another device", () => {
  const rosters = {
    home: { ada: seat("lounge"), bo: seat("lounge") },
    work: { bo: seat("standup") },
  };

  it("is the account's own seat anywhere while this device is not in a call", () => {
    expect(seatElsewhere(rosters, "ada", null)).toEqual({
      serverId: "home",
      channelId: "lounge",
    });
    expect(seatElsewhere(rosters, "bo", null)).not.toBeNull();
  });

  it("is not the seat this device holds itself", () => {
    expect(
      seatElsewhere(rosters, "ada", { serverId: "home", channelId: "lounge" }),
    ).toBeNull();
  });

  it("is a seat in another channel or server than this device's", () => {
    expect(
      seatElsewhere(rosters, "ada", { serverId: "home", channelId: "games" }),
    ).toEqual({ serverId: "home", channelId: "lounge" });
    expect(
      seatElsewhere(rosters, "bo", { serverId: "home", channelId: "lounge" }),
    ).toEqual({ serverId: "work", channelId: "standup" });
  });

  it("is none when only others sit in voice", () => {
    expect(seatElsewhere(rosters, "cy", null)).toBeNull();
    expect(seatElsewhere({}, "ada", null)).toBeNull();
  });
});
