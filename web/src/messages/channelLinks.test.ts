import { describe, expect, it } from "vitest";

import type { ServerDetail } from "../servers/types.ts";
import {
  channelAt,
  channelOptions,
  channelSuggestions,
} from "./channelLinks.ts";

const channel = (
  id: string,
  name: string,
  kind: "text" | "voice",
  category_id: string | null,
  position: number,
) => ({ id, name, kind, category_id, position, server_id: "s1" });

const server = {
  categories: [
    { id: "k1", name: "Projekte", position: 0 },
    { id: "k2", name: "Archiv", position: 1 },
  ],
  channels: [
    channel("c1", "pläne", "text", "k1", 0),
    channel("c2", "pläne", "text", "k2", 0),
    channel("c3", "Planung", "voice", null, 0),
    channel("tmp:1", "plakate", "text", null, 1),
  ],
} as unknown as ServerDetail;

describe("channel suggestions (GEL-338)", () => {
  const typedAt = (text: string) => channelAt(text, text.length)?.query ?? null;

  it("open after a # and a letter", () => {
    expect(typedAt("siehe #pl")).toBe("pl");
    expect(typedAt("(#ä")).toBe("ä");
    for (const text of [
      "#",
      "# ",
      "## Titel",
      "#1",
      "a#pl",
      "`#pl",
      "```\n#pl",
      "\\#pl",
      "https://example.org/#pl",
    ])
      expect(typedAt(text), text).toBeNull();
  });

  it("offer text and voice channels, two of one name by their category", () => {
    const found = channelSuggestions("pl", channelOptions(server));
    expect(
      found.map(({ id, kind, category }) => [id, kind, category]).sort(),
    ).toEqual([
      ["c1", "text", "Projekte"],
      ["c2", "text", "Archiv"],
      ["c3", "voice", null],
    ]);
  });
});
