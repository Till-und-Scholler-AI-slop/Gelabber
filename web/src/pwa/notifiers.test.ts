import { describe, expect, it } from "vitest";

import { announcedElsewhere, notifiersOf } from "./notifiers.ts";

describe("who announces the account's messages (GEL-125)", () => {
  it("leaves a conversation shown in front to the client showing it", () => {
    const notifiers = notifiersOf({ front: ["ch1"], native: false });
    expect(announcedElsewhere("ch1", notifiers)).toBe("viewed");
    expect(announcedElsewhere("ch2", notifiers)).toBeNull();
  });

  it("stays quiet while the desktop app announces", () => {
    const notifiers = notifiersOf({ front: [], native: true });
    expect(announcedElsewhere("ch1", notifiers)).toBe("native");
    // Shown in front somewhere says more than who announces.
    expect(
      announcedElsewhere("ch1", notifiersOf({ front: ["ch1"], native: true })),
    ).toBe("viewed");
  });

  it("announces as before when nobody says otherwise", () => {
    expect(announcedElsewhere("ch1", notifiersOf({}))).toBeNull();
    expect(
      announcedElsewhere(
        "ch1",
        notifiersOf({ front: "ch1" as unknown, native: "yes" as unknown }),
      ),
    ).toBeNull();
  });
});
