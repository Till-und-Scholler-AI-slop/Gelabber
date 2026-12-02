import { describe, expect, it } from "vitest";

import type { ServerDetail } from "../servers/types.ts";
import { railCallLines, railCalls, railMarker } from "./railCalls.ts";

const seat = (channelId: string) => ({
  channelId,
  muted: false,
  deafened: false,
});

const detail = {
  channels: [
    { id: "lounge", name: "Lounge", kind: "voice" },
    { id: "kino", name: "Kino", kind: "voice" },
    { id: "werkstatt", name: "Werkstatt", kind: "voice" },
  ],
  members: ["Ada", "Bo", "Cy", "Dee", "Eve"].map((name) => ({
    user_id: name.toLowerCase(),
    name,
  })),
} as unknown as ServerDetail;

describe("a server's calls on its rail tile", () => {
  it("are none while nobody sits in a voice channel", () => {
    expect(railCalls(undefined, undefined)).toEqual([]);
    expect(railCalls({}, {})).toEqual([]);
    expect(railMarker([])).toBeNull();
  });

  it("are one per occupied channel, with a Live first and then the fuller", () => {
    const calls = railCalls(
      {
        ada: seat("lounge"),
        bo: seat("lounge"),
        cy: seat("lounge"),
        dee: seat("kino"),
        eve: seat("werkstatt"),
      },
      { werkstatt: { eve: { s: true } } },
    );
    expect(calls.map((call) => call.channelId)).toEqual([
      "werkstatt",
      "lounge",
      "kino",
    ]);
    expect(calls.map((call) => call.live)).toEqual([true, false, false]);
    expect(calls[1]?.userIds.sort()).toEqual(["ada", "bo", "cy"]);
  });

  it("mark the tile as live only while someone seated there is", () => {
    expect(railMarker(railCalls({ ada: seat("lounge") }, {}))).toBe("voice");
    expect(
      railMarker(
        railCalls({ ada: seat("lounge") }, { lounge: { ada: { s: true } } }),
      ),
    ).toBe("live");
    // A Live left over from someone who is no longer seated marks nothing.
    expect(
      railMarker(
        railCalls({ ada: seat("lounge") }, { kino: { bo: { s: true } } }),
      ),
    ).toBe("voice");
  });
});

describe("the tooltip's lines for a server's calls", () => {
  it("name the channel and up to three people, and count the others", () => {
    const calls = railCalls(
      {
        eve: seat("lounge"),
        dee: seat("lounge"),
        cy: seat("lounge"),
        bo: seat("lounge"),
        ada: seat("lounge"),
      },
      {},
    );
    expect(railCallLines(calls, detail)).toEqual({
      lines: [
        {
          channel: "Lounge",
          names: ["Ada", "Bo", "Cy"],
          more: 2,
          live: false,
        },
      ],
      more: 0,
    });
  });

  it("have no '+n' while everyone fits", () => {
    const calls = railCalls({ bo: seat("lounge"), ada: seat("lounge") }, {});
    expect(railCallLines(calls, detail).lines).toEqual([
      { channel: "Lounge", names: ["Ada", "Bo"], more: 0, live: false },
    ]);
  });

  it("list two channels and count the others", () => {
    const calls = railCalls(
      { ada: seat("lounge"), bo: seat("kino"), cy: seat("werkstatt") },
      { kino: { bo: { s: true } } },
    );
    const { lines, more } = railCallLines(calls, detail);
    expect(lines.map((line) => [line.channel, line.live])).toEqual([
      ["Kino", true],
      ["Lounge", false],
    ]);
    expect(more).toBe(1);
  });

  it("wait for the server's detail, and skip what it does not list", () => {
    const calls = railCalls(
      { ada: seat("lounge"), guest: seat("lounge"), bo: seat("hidden") },
      {},
    );
    expect(railCallLines(calls, undefined)).toEqual({ lines: [], more: 0 });
    // The hidden channel has no line; the unknown person is only counted.
    expect(railCallLines(calls, detail)).toEqual({
      lines: [{ channel: "Lounge", names: ["Ada"], more: 1, live: false }],
      more: 0,
    });
  });
});
