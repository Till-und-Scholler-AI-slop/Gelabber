import { describe, expect, it } from "vitest";

import { noteText, parseNews, parsePage } from "./elements.ts";

const row = (kind: string, data: unknown) => ({
  id: "e1",
  author_id: "mira",
  z: 1,
  revision: 7,
  kind,
  data,
});
const shapeOf = (kind: string, data: unknown) => {
  const news = parseNews({ op: "wb", s: "s1", n: 7, set: row(kind, data) });
  return news && "set" in news ? news.set.shape : undefined;
};

describe("an element from the server", () => {
  it("is read in each of its four kinds", () => {
    for (const [kind, data] of [
      ["pen", { color: "red", size: "s", points: [0, 0, 4, -4] }],
      ["note", { color: "text", x: -5, y: 9, text: "Hallo\nihr" }],
      ["rect", { color: "blue", size: "m", x: 0, y: 0, w: 1, h: 20 }],
      ["arrow", { color: "violet", size: "l", x: 0, y: 0, x2: -8, y2: 3 }],
    ] as const)
      expect(shapeOf(kind, data)).toEqual({ kind, data });
  });

  it("counts, but shows nothing, when this client does not know it", () => {
    expect(shapeOf("image", { src: "x" })).toBeNull();
    expect(
      shapeOf("rect", { color: "pink", size: "m", x: 0, y: 0, w: 1, h: 1 }),
    ).toBeNull();
    expect(
      shapeOf("arrow", { color: "red", size: "xl", x: 0, y: 0, x2: 1, y2: 1 }),
    ).toBeNull();
    expect(
      shapeOf("pen", { color: "red", size: "s", points: [0, 0, 4] }),
    ).toBeNull();
  });

  it("does not take the rest of the page with it when it is broken", () => {
    const page = parsePage({
      revision: 9,
      floor: 0,
      more: false,
      limit: 5000,
      elements: [
        { id: 5 },
        row("note", { color: "red", x: 0, y: 0, text: "x" }),
      ],
      removed: [{ id: "gone", revision: 8 }, "?"],
    });
    expect(page?.elements.map(({ id }) => id)).toEqual(["e1"]);
    expect(page?.removed).toEqual([{ id: "gone", revision: 8 }]);
    expect(parsePage({ elements: [], removed: [] })).toBeNull();
  });
});

describe("a typed note", () => {
  it("is sent as the server takes it", () => {
    expect(noteText("  Hallo\r\nihr\tda\u0007 \n")).toBe("Hallo\nihr da");
    expect(noteText(" \n ")).toBe("");
    expect([...noteText("🍿".repeat(600))]).toHaveLength(500);
  });
});
