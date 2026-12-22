import { describe, expect, it } from "vitest";

import {
  gapsFor,
  standing,
  stepped,
  withChannelLast,
  withMove,
  type ListMove,
} from "./channelMoves.ts";
import { listed, serverOf } from "./channelMoves.testing.ts";

/** Steps `id` until it stands still and lists the order after each. */
function walk(
  start: ReturnType<typeof serverOf>,
  id: string,
  by: 1 | -1,
  unseen?: ReadonlySet<string>,
) {
  const seen: string[] = [];
  let server = start;
  for (;;) {
    const kind = server.categories.some((c) => c.id === id)
      ? "category"
      : "channel";
    const move = stepped(server, kind, id, by, unseen);
    if (!move) return seen;
    server = withMove(server, move);
    seen.push(listed(server));
  }
}

describe("a step up or down", () => {
  it("takes a text channel through every place of the list and back", () => {
    const server = serverOf("t u v1* | X: a b | Y:");
    const down = [
      "u t v1* | X: a b | Y:",
      "u v1* | X: t a b | Y:",
      "u v1* | X: a t b | Y:",
      "u v1* | X: a b t | Y:",
      "u v1* | X: a b | Y: t",
    ];
    expect(walk(server, "t", 1)).toEqual(down);
    expect(walk(serverOf(down.at(-1)!), "t", -1)).toEqual([
      ...down.slice(0, -1).reverse(),
      "t u v1* | X: a b | Y:",
    ]);
  });

  it("keeps a voice channel below the text channels without a category", () => {
    const server = serverOf("t v1* v2* | X: a");
    expect(walk(server, "v2", -1)).toEqual(["t v2* v1* | X: a"]);
    expect(walk(server, "v2", 1)).toEqual([
      "t v1* | X: v2* a",
      "t v1* | X: a v2*",
    ]);
  });

  // The category shows the rooms without one at its top (rows.ts): their end
  // and its own start look the same, so they are one step.
  it("makes one step where the voice heading's category goes on", () => {
    const server = serverOf("t v1* v2* | X: a | Sprachkanäle: w1* w2*");
    expect(walk(server, "w1", -1)).toEqual([
      "t v1* w1* v2* | X: a | Sprachkanäle: w2*",
      "t w1* v1* v2* | X: a | Sprachkanäle: w2*",
      "t v1* v2* | X: a w1* | Sprachkanäle: w2*",
      "t v1* v2* | X: w1* a | Sprachkanäle: w2*",
    ]);
  });

  // GEL-182: the user pinned or hid p and q. Every step shows, and passes
  // no more of them than it has to.
  it("goes past the channels the user does not see there", () => {
    const unseen = new Set(["p", "q"]);
    const server = serverOf("t | X: p a q b | Y: c");
    expect(walk(server, "c", -1, unseen)).toEqual([
      "t | X: p a q b c | Y:",
      "t | X: p a q c b | Y:",
      "t | X: p c a q b | Y:",
      "t c | X: p a q b | Y:",
      "c t | X: p a q b | Y:",
    ]);
    expect(walk(server, "t", 1, unseen)).toEqual(
      [
        "| X: t p a q b | Y: c",
        "| X: p a t q b | Y: c",
        "| X: p a q b t | Y: c",
        "| X: p a q b | Y: t c",
        "| X: p a q b | Y: c t",
      ].map((line) => ` ${line}`),
    );
  });

  it("moves a category with its channels", () => {
    const server = serverOf("t | X: a | Y: b | Z:");
    expect(walk(server, "Z", -1)).toEqual([
      "t | X: a | Z: | Y: b",
      "t | Z: | X: a | Y: b",
    ]);
    expect(walk(server, "X", 1)).toEqual([
      "t | Y: b | X: a | Z:",
      "t | Y: b | Z: | X: a",
    ]);
  });

  it("names no row the server does not know yet", () => {
    const server = serverOf("t | X: a tmp:1 | tmp:2:");
    expect(stepped(server, "channel", "tmp:1", -1)).toBeNull();
    expect(stepped(server, "category", "X", 1)).toBeNull();
    const t = server.channels[0]!;
    expect(gapsFor(server, t).flat()).toEqual([
      { category: null, after: null },
      { category: "X", after: null },
      { category: "X", after: "a" },
    ]);
  });
});

describe("a move", () => {
  const server = serverOf("t u | X: a b | Y:");
  const move = (id: string, category: string | null, after: string | null) =>
    listed(
      withMove(server, {
        kind: "channel",
        id,
        to: { category, after },
      } satisfies ListMove),
    );

  it("puts a channel first, after another one and into an empty category", () => {
    expect(move("b", null, null)).toBe("b t u | X: a | Y:");
    expect(move("t", "X", "a")).toBe("u | X: a t b | Y:");
    expect(move("a", "Y", null)).toBe("t u | X: b | Y: a");
  });

  it("puts a channel last when only its category changes", () => {
    const moved = withMove(server, {
      kind: "channel",
      id: "t",
      to: { category: "X", after: null },
    });
    expect(listed(withChannelLast(moved, "t"))).toBe("u | X: a b t | Y:");
  });
});

describe("where a row stands", () => {
  const server = serverOf("t u v1* | X: a b c | Sprachkanäle: w1*");
  it("counts within what its heading shows", () => {
    expect(standing(server, "channel", "u")).toEqual({
      position: 2,
      count: 2,
      heading: null,
    });
    expect(standing(server, "channel", "c")).toEqual({
      position: 3,
      count: 3,
      heading: "X",
    });
    expect(standing(server, "channel", "w1")).toEqual({
      position: 2,
      count: 2,
      heading: "Sprachkanäle",
    });
    // Without the one the user does not see there.
    expect(standing(server, "channel", "c", new Set(["b"]))).toEqual({
      position: 2,
      count: 2,
      heading: "X",
    });
    expect(standing(server, "category", "Sprachkanäle")).toEqual({
      position: 2,
      count: 2,
      heading: null,
    });
  });
});
