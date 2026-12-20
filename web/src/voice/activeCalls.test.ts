import { describe, expect, it } from "vitest";

import type { ServerDetail } from "../servers/types.ts";
import {
  activeCalls,
  freshRows,
  heldRows,
  personCall,
  type CallServer,
} from "./activeCalls.ts";

const NAMES = ["ada", "bo", "cy", "dee", "eve", "me"];
/** A server whose voice channels are `rooms`: channel → who sits there, a
 * name with "*" live. */
function server(
  id: string,
  rooms: Record<string, string[]>,
  unlisted: string[] = [],
): CallServer {
  const seats: Record<string, CallServer["seats"][string]> = {};
  const live: Record<string, Record<string, { s: true }>> = {};
  for (const [channelId, people] of Object.entries(rooms))
    for (const person of people) {
      const userId = person.replace("*", "");
      seats[userId] = { channelId, muted: false, deafened: false };
      if (person.endsWith("*"))
        live[channelId] = { ...live[channelId], [userId]: { s: true } };
    }
  return {
    detail: {
      id,
      name: id.toUpperCase(),
      channels: Object.keys(rooms)
        .filter((channel) => !unlisted.includes(channel))
        .map((channel) => ({ id: channel, name: channel, kind: "voice" })),
      members: NAMES.map((name) => ({ user_id: name, name })),
    } as unknown as ServerDetail,
    seats,
    live,
  };
}
const viewer = (
  over: Partial<{ friends: string[]; blocked: string[]; call: string }> = {},
) => ({
  id: "me",
  friends: new Set(over.friends),
  blocked: new Set(over.blocked),
  call: over.call ?? null,
});

describe("the calls of all servers (GEL-241)", () => {
  it("puts a Live first, then a call with a friend, then the fuller one", () => {
    const calls = activeCalls(
      [
        server("s1", { small: ["ada"], full: ["bo", "cy", "dee"] }),
        server("s2", { friends: ["eve"], kino: ["ada*"] }),
      ],
      viewer({ friends: ["eve"] }),
    );
    expect(calls.map((call) => call.key)).toEqual([
      "s2/kino",
      "s2/friends",
      "s1/full",
      "s1/small",
    ]);
  });

  it("leaves out a channel the detail does not list", () => {
    const calls = activeCalls(
      [server("s1", { lounge: ["ada"], secret: ["bo"] }, ["secret"])],
      viewer(),
    );
    expect(calls.map((call) => call.key)).toEqual(["s1/lounge"]);
  });

  it("shows who is live first, then friends, then by name", () => {
    const [call] = activeCalls(
      [server("s1", { lounge: ["cy", "bo", "ada", "dee*"] })],
      viewer({ friends: ["cy"] }),
    );
    expect(call!.people.map((person) => person.name)).toEqual([
      "dee",
      "cy",
      "ada",
      "bo",
    ]);
  });

  it("only counts blocked and unknown people, and watches no blocked one", () => {
    const [call] = activeCalls(
      [server("s1", { lounge: ["ada*", "bo*", "stranger"] })],
      viewer({ blocked: ["ada"] }),
    );
    expect(call!.people.map((person) => person.name)).toEqual(["bo"]);
    expect(call!.count).toBe(3);
    expect(call!.watch).toEqual(["bo"]);
  });

  it("watches others' Lives, not the own", () => {
    const [call] = activeCalls(
      [server("s1", { lounge: ["me*", "bo*"] })],
      viewer(),
    );
    expect(call!.watch).toEqual(["bo"]);
  });

  it("counts the own seat before the gateway's echo of a join or a move", () => {
    const own = (rooms: Record<string, string[]>) =>
      activeCalls([server("s1", rooms)], viewer({ call: "s1/lounge" })).map(
        (call) => [call.key, call.count],
      );
    expect(own({ lounge: [], kino: ["bo"] })).toEqual([
      ["s1/kino", 1],
      ["s1/lounge", 1],
    ]);
    expect(own({ lounge: ["ada"], kino: ["me"] })).toEqual([["s1/lounge", 2]]);
  });
});

describe("where a person is (GEL-241)", () => {
  it("is the channel they are live in, otherwise the first one", () => {
    const quiet = server("s1", { lounge: ["ada"] });
    const live = server("s2", { kino: ["ada*"] });
    expect(personCall([quiet, live], "ada")).toMatchObject({
      channel: { id: "kino" },
      live: true,
    });
    const other = server("s3", { garten: ["ada"] });
    expect(personCall([quiet, other], "ada")).toMatchObject({
      channel: { id: "lounge" },
      live: false,
    });
  });

  it("is nowhere without a seat, and in a channel the detail does not list", () => {
    expect(personCall([server("s1", { lounge: ["bo"] })], "ada")).toBeNull();
    expect(
      personCall([server("s1", { secret: ["ada"] }, ["secret"])], "ada"),
    ).toBeNull();
  });
});

describe("rows under a pointer (GEL-241)", () => {
  it("keep their places: an ended call too, and a new one comes last", () => {
    const calls = (rooms: Record<string, string[]>) =>
      activeCalls([server("s1", rooms)], viewer());
    const before = freshRows(calls({ a: ["ada", "bo"], b: ["cy"] }));
    const rows = heldRows(before, calls({ b: ["cy"], c: ["dee*", "eve"] }));
    expect(rows.map((row) => [row.key, row.ended])).toEqual([
      ["s1/a", true],
      ["s1/b", false],
      ["s1/c", false],
    ]);
  });
});
