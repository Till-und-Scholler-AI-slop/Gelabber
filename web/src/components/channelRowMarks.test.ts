import { describe, expect, it } from "vitest";

import { trailingMarks } from "./channelRowMarks.ts";

const none = { mention: false, live: false, draft: false, lock: false };

// Design review F25 (GEL-512): lock, "@" and "Live" together left a long
// voice channel's name a few letters.
describe("the marks after a channel row's name", () => {
  it("shows two at most: the mention and the Live before a draft and the lock", () => {
    expect(
      trailingMarks({ mention: true, live: true, draft: true, lock: true }),
    ).toEqual({ mention: true, live: true, draft: false, lock: false });
    expect(trailingMarks({ ...none, mention: true, lock: true })).toEqual({
      ...none,
      mention: true,
      lock: true,
    });
    expect(
      trailingMarks({ ...none, live: true, draft: true, lock: true }),
    ).toEqual({ ...none, live: true, draft: true });
  });

  it("shows a lone mark", () => {
    expect(trailingMarks({ ...none, lock: true })).toEqual({
      ...none,
      lock: true,
    });
    expect(trailingMarks(none)).toEqual(none);
  });
});
