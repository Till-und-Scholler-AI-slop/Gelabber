import { describe, expect, it } from "vitest";

import { formatCallDuration } from "./callDuration.ts";
import { statusRights } from "./callStatus.ts";

describe("the duration of a call", () => {
  it.each([
    [0, "0:00"],
    [7_999, "0:07"],
    [754_000, "12:34"],
    [3_730_000, "1:02:10"],
    [360_000_000, "100:00:00"],
    // This device's clock can be a little behind the server's.
    [-400, "0:00"],
  ])("%i ms reads %s", (ms, text) => {
    expect(formatCallDuration(ms)).toBe(text);
  });
});

describe("the rights to a channel's status", () => {
  const member = { id: "s1", role: "member" as const, permissions: [] };
  const seats = { ada: { channelId: "sofa" }, bob: { channelId: "other" } };
  const calls = {
    sofa: { since: 1, startedAt: 1, status: "Raid" },
    other: { since: 1, startedAt: 1, status: null },
  };

  it("let whoever sits there set and clear it", () => {
    expect(statusRights(member, "sofa", seats, calls, "ada")).toEqual({
      set: true,
      clear: true,
    });
    expect(statusRights(member, "other", seats, calls, "bob")).toEqual({
      set: true,
      clear: false,
    });
  });

  it("let only managers and moderators clear it from outside", () => {
    const nothing = { set: false, clear: false };
    expect(statusRights(member, "sofa", seats, calls, "bob")).toEqual(nothing);
    for (const right of ["manage_channels", "moderate_members"] as const) {
      const manager = { ...member, permissions: [right] };
      expect(statusRights(manager, "sofa", seats, calls, "bob")).toEqual({
        set: false,
        clear: true,
      });
      expect(statusRights(manager, "other", seats, calls, "ada")).toEqual(
        nothing,
      );
    }
  });

  it("are none on a v0.24 server", () => {
    expect(statusRights(member, "sofa", seats, undefined, "ada")).toEqual({
      set: false,
      clear: false,
    });
  });
});
