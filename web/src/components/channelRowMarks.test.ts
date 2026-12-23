import { describe, expect, it } from "vitest";

import { trailingMarks } from "./channelRowMarks.ts";

const nothing = { mention: false, live: false, draft: false, lock: false };
const none = { ...nothing, seats: false, warning: false };

// Design review F25 (GEL-512): lock, "@" and "Live" together left a long
// voice channel's name a few letters.
describe("the marks after a channel row's name", () => {
  it("shows two at most: the mention and the Live before a draft and the lock", () => {
    expect(
      trailingMarks({
        ...none,
        mention: true,
        live: true,
        draft: true,
        lock: true,
      }),
    ).toEqual({ mention: true, live: true, draft: false, lock: false });
    expect(trailingMarks({ ...none, mention: true, lock: true })).toEqual({
      ...nothing,
      mention: true,
      lock: true,
    });
    expect(
      trailingMarks({ ...none, live: true, draft: true, lock: true }),
    ).toEqual({ ...nothing, live: true, draft: true });
  });

  it("shows a lone mark", () => {
    expect(trailingMarks({ ...none, lock: true })).toEqual({
      ...nothing,
      lock: true,
    });
    expect(trailingMarks(none)).toEqual(nothing);
  });
  it("gives a content warning the room of one (GEL-264)", () => {
    expect(
      trailingMarks({ ...none, warning: true, mention: true, lock: true }),
    ).toEqual({ ...nothing, mention: true });
  });
  it("gives how full a channel is the room of one (GEL-158)", () => {
    const seats = { ...none, seats: true };
    expect(trailingMarks({ ...seats, draft: true, lock: true })).toEqual({
      ...nothing,
      draft: true,
    });
    expect(
      trailingMarks({ ...seats, mention: true, live: true, lock: true }),
    ).toEqual({ ...nothing, mention: true, live: true });
  });
});
