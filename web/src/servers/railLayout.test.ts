import { describe, expect, it } from "vitest";

import {
  arranged,
  dropAt,
  dropped,
  folderLabel,
  grouped,
  layoutOf,
  movedTo,
  railRows,
  relabelled,
  sameLayout,
  stepped,
  takenOut,
  ungrouped,
  type RailLayout,
} from "./railLayout.ts";
import type { RailFolder, Server } from "./types.ts";

/** "a (b c) d" is a layout with the folder F of b and c; a second folder is
 * G. */
const parse = (text: string): RailLayout => {
  const names = ["F", "G"];
  return (text.match(/\([^)]*\)|\w+/g) ?? []).map((part) =>
    part.startsWith("(")
      ? {
          folder: {
            ...look(names.shift()!),
            servers: part.slice(1, -1).split(" "),
          },
        }
      : { server: part },
  );
};
const look = (id: string): RailFolder => ({ id, name: null, color: null });
const print = (layout: RailLayout) =>
  layout
    .map((item) =>
      "server" in item ? item.server : `(${item.folder.servers.join(" ")})`,
    )
    .join(" ");
const listOf = (layout: RailLayout): Server[] =>
  arranged(
    print(layout)
      .replace(/[()]/g, "")
      .split(" ")
      .map((id) => ({ id, name: id }) as Server),
    layout,
  );

describe("the layout of the server list", () => {
  it("groups the servers by their folder and gives the same list back", () => {
    for (const text of ["a b c", "a (b c) d", "(a b) (c d)"])
      expect(print(layoutOf(listOf(parse(text))))).toBe(text);
  });

  it("shows a server left alone in its folder as a server", () => {
    const [a, b] = listOf(parse("(a b)"));
    expect(print(layoutOf([a!]))).toBe("a");
    expect(
      print(
        layoutOf([
          a!,
          {
            ...b!,
            rail_folder: null,
            stats_since: "2026-12-21T00:00:00Z",
            adult: false,
            adult_notice: false,
            accent: null,
            whiteboard: true,
            webhooks: true,
          },
        ]),
      ),
    ).toBe("a b");
  });

  it("puts a server the layout does not name last, in no folder", () => {
    const servers = listOf(parse("(a b) (c d)"));
    expect(print(layoutOf(arranged(servers, parse("c (b a)"))))).toBe(
      "c (b a) d",
    );
  });

  it("tells a folder's look from its servers", () => {
    const layout = parse("a (b c)");
    expect(sameLayout(layout, parse("a (b c)"))).toBe(true);
    expect(sameLayout(layout, relabelled(layout, "F", { name: "x" }))).toBe(
      false,
    );
    expect(sameLayout(layout, parse("a b c"))).toBe(false);
  });
});

describe("moving on the rail", () => {
  const cases = (
    of: (layout: RailLayout, id: string) => RailLayout,
    ...rows: [from: string, id: string, to: string][]
  ) => {
    for (const [from, id, to] of rows)
      expect(print(of(parse(from), id)), `${id} in ${from}`).toBe(to);
  };

  it("steps among the servers of a folder, or on the rail over a folder", () => {
    cases(
      (layout, id) => stepped(layout, id, 1),
      ["a (b c) d", "a", "(b c) a d"],
      ["a (b c) d", "F", "a d (b c)"],
      ["a (b c) d", "b", "a (c b) d"],
      ["a (b c) d", "c", "a (b c) d"],
      ["a (b c) d", "d", "a (b c) d"],
    );
    cases(
      (layout, id) => stepped(layout, id, -1),
      ["a (b c) d", "d", "a d (b c)"],
      ["a (b c) d", "c", "a (c b) d"],
      ["a (b c) d", "b", "a (b c) d"],
    );
  });

  it("puts a server into a folder, and out behind it", () => {
    cases(
      (layout, id) => movedTo(layout, id, { folder: "F", before: null }),
      ["a (b c) d", "a", "(b c a) d"],
      ["(a b) (c d) e", "c", "(a b c) d e"],
      ["a (b c) d", "F", "a (b c) d"],
    );
    cases(
      takenOut,
      ["a (b c x) d", "b", "a (c x) b d"],
      ["a (b c) d", "b", "a c b d"],
      ["a (b c) d", "a", "a (b c) d"],
    );
  });

  it("makes a folder where its first server stood", () => {
    const make = (from: string, ...ids: string[]) =>
      print(grouped(parse(from), look("new"), ids));
    expect(make("a b c", "a", "c")).toBe("(a c) b");
    expect(make("a b c", "c", "a")).toBe("b (c a)");
    // Out of another folder, which dissolves.
    expect(make("a (b c) d", "c", "d")).toBe("a (c d) b");
  });

  it("puts a dissolved folder's servers in its place", () => {
    cases(ungrouped, ["a (b c) d", "F", "a b c d"]);
  });
});

describe("the rows", () => {
  const ids = (text: string, closed: string[]) =>
    railRows(listOf(parse(text)), closed).map((row) => row.id);

  it("list an open folder's servers under it, a closed one's not", () => {
    expect(ids("a (b c) d", [])).toEqual(["a", "F", "b", "c", "d"]);
    expect(ids("a (b c) d", ["F"])).toEqual(["a", "F", "d"]);
  });
});

describe("dropping a tile", () => {
  /** The rail after `id` is let go `y` rows down. */
  const drop = (from: string, id: string, y: number, closed: string[] = []) => {
    const layout = parse(from);
    const rows = railRows(listOf(layout), closed);
    return print(dropped(layout, id, dropAt(rows, id, y), look("new")));
  };

  it("goes into the gap beside a tile's edges", () => {
    expect(drop("a b c", "a", 1.9)).toBe("b a c");
    expect(drop("a b c", "c", 0.1)).toBe("c a b");
    expect(drop("a b c", "a", 7)).toBe("b c a");
    expect(drop("a b c", "c", -2)).toBe("c a b");
    expect(drop("a b c", "b", 1.5)).toBe("a b c");
  });

  it("makes a folder on a server's middle and joins one on a folder's", () => {
    expect(drop("a b c", "a", 2.5)).toBe("b (c a)");
    expect(drop("a (b c) d", "a", 1.5)).toBe("(b c a) d");
    expect(drop("a (b c) d", "d", 1.5, ["F"])).toBe("a (b c d)");
  });

  it("goes into an open folder between its servers, and out past them", () => {
    // Rows: a F b c d.
    expect(drop("a (b c) d", "a", 1.9)).toBe("(a b c) d");
    expect(drop("a (b c) d", "a", 2.5)).toBe("(b a c) d");
    expect(drop("a (b c) d", "a", 3.9)).toBe("(b c a) d");
    expect(drop("a (b c) d", "a", 4.1)).toBe("(b c) a d");
    expect(drop("a (b c x)", "b", 5.2)).toBe("a (c x) b");
    expect(drop("a (b c) d", "c", 0.1)).toBe("c a b d");
  });

  it("puts a folder only beside servers and folders", () => {
    // Rows: a F b c G d e.
    expect(drop("a (b c) (d e)", "G", 1.6)).toBe("a (d e) (b c)");
    expect(drop("a (b c) (d e)", "G", 0.3)).toBe("(d e) a (b c)");
    expect(drop("a (b c) (d e)", "F", 6.5)).toBe("a (d e) (b c)");
    expect(drop("a (b c) (d e)", "F", 0.5)).toBe("(b c) a (d e)");
  });
});

describe("a folder's label", () => {
  const servers = (...names: string[]) => names.map((name) => ({ name }));
  const unnamed = { name: null };

  it("is its name, else its servers' names", () => {
    expect(folderLabel({ name: "Spiele" }, servers("A", "B"))).toBe("Spiele");
    expect(folderLabel(unnamed, servers("A", "B"))).toBe("A und B");
    expect(folderLabel(unnamed, servers("A", "B", "C"))).toBe("A, B und C");
    expect(folderLabel(unnamed, servers("A", "B", "C", "D"))).toBe(
      "A, B und 2 weitere",
    );
  });
});
