import { afterEach, describe, expect, it } from "vitest";

import { announcesLives, setLiveNoticeServers } from "./liveNoticeServers.ts";

describe("where a Live is announced", () => {
  afterEach(() => setLiveNoticeServers([]));

  it("holds for the servers last set, and for none before", () => {
    expect(announcesLives("srv")).toBe(false);
    setLiveNoticeServers(["srv", "call"]);
    expect(announcesLives("srv")).toBe(true);
    expect(announcesLives("call")).toBe(true);
    expect(announcesLives("other")).toBe(false);
    setLiveNoticeServers(["call"]);
    expect(announcesLives("srv")).toBe(false);
  });
});
