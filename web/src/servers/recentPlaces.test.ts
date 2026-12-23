import { beforeEach, describe, expect, it } from "vitest";

import { conversationFromPath, useRecentPlaces } from "./recentPlaces.ts";

const CHANNEL = "00000000-0000-4000-8000-0000000000c1";

beforeEach(() => useRecentPlaces.setState({ byUser: {} }));

describe("recent places", () => {
  it("reads channels and direct messages from their paths only", () => {
    expect(conversationFromPath(`/s/s1/c/${CHANNEL}`)).toBe(CHANNEL);
    expect(conversationFromPath(`/d/${CHANNEL}`)).toBe(CHANNEL);
    for (const path of [
      "/",
      `/s/${CHANNEL}`,
      `/s/${CHANNEL}/settings`,
      "/d",
      "/d/friends",
      "/d/requests",
      "/d/operator",
      "/settings/appearance",
    ])
      expect(conversationFromPath(path)).toBeNull();
  });

  it("keeps the last 20, newest first and each once", () => {
    const { visit } = useRecentPlaces.getState();
    for (let n = 1; n <= 22; n++) visit("u1", `c${n}`);
    visit("u1", "c10");
    const mine = useRecentPlaces.getState().byUser.u1;
    expect(mine).toHaveLength(20);
    expect(mine.slice(0, 3)).toEqual(["c10", "c22", "c21"]);
    expect(mine.filter((id) => id === "c10")).toHaveLength(1);
    expect(mine.at(-1)).toBe("c3");
  });

  it("keeps one list per account", () => {
    const { visit } = useRecentPlaces.getState();
    visit("u1", "c1");
    visit("u2", "d1");
    expect(useRecentPlaces.getState().byUser).toEqual({
      u1: ["c1"],
      u2: ["d1"],
    });
  });
});
