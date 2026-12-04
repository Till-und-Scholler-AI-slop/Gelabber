import { describe, expect, it } from "vitest";

import { railChannel, railTarget } from "./lastChannel.ts";

describe("rail tile target", () => {
  it("returns to the channel last open", () => {
    expect(railChannel("c-memes", false)).toBe("c-memes");
  });

  it("opens the overview on a first visit and while a voice room is busy", () => {
    expect(railChannel(undefined, false)).toBeUndefined();
    expect(railChannel("c-memes", true)).toBeUndefined();
  });
});

describe("where the rail tile says it leads", () => {
  const channels = [
    { id: "c-memes", name: "memes", kind: "text" as const },
    { id: "v-sofa", name: "Sofa", kind: "voice" as const },
  ];

  it("is the overview on a first visit and while a voice room is busy", () => {
    expect(railTarget(undefined, false, channels)).toEqual({
      kind: "overview",
    });
    expect(railTarget("c-memes", true, channels)).toEqual({
      kind: "overview",
    });
  });

  it("is the channel last open, with its name and kind", () => {
    expect(railTarget("c-memes", false, channels)).toEqual({
      kind: "channel",
      id: "c-memes",
      name: "memes",
      voice: false,
    });
    expect(railTarget("v-sofa", false, channels)).toMatchObject({
      name: "Sofa",
      voice: true,
    });
  });

  it("is that channel without a name until the server's channels are known", () => {
    expect(railTarget("c-memes", false, undefined)).toEqual({
      kind: "channel",
      id: "c-memes",
      name: null,
      voice: false,
    });
  });

  it("is the overview once the remembered channel is gone", () => {
    expect(railTarget("c-deleted", false, channels)).toEqual({
      kind: "overview",
    });
  });
});
