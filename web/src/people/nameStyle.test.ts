import { describe, expect, it } from "vitest";

import type { ServerRole } from "../servers/types.ts";
import { nameStyle, personalStyles, PLAIN_NAME } from "./nameStyle.ts";

function role(
  id: string,
  position: number,
  color: ServerRole["color"],
  extra: Partial<ServerRole> = {},
): ServerRole {
  return {
    id,
    server_id: "s",
    name: id,
    color,
    color2: null,
    icon: null,
    permissions: [],
    position,
    hoist: false,
    mentionable: false,
    created_at: "2026-12-01T00:00:00Z",
    ...extra,
  };
}

const server = {
  roles: [
    role("plain", 0, "none", { icon: "🛡️" }),
    role("mods", 1, "blue", { color2: "violet", icon: "⭐" }),
    role("regulars", 2, "green"),
  ],
};

describe("nameStyle (GEL-321, GEL-82)", () => {
  it("colours a name by the highest role with a colour, with its gradient", () => {
    expect(nameStyle({ role_ids: ["regulars", "mods"] }, server).paint).toEqual(
      { kind: "role", color: "blue", color2: "violet" },
    );
    expect(nameStyle({ role_ids: ["regulars"] }, server).paint).toEqual({
      kind: "role",
      color: "green",
      color2: null,
    });
  });

  it("lets a role colour beat the person's own, and keeps their font", () => {
    const style = nameStyle(
      { role_ids: ["regulars"], name_font: "italic", name_color: "red" },
      server,
    );
    expect(style.paint).toEqual({ kind: "role", color: "green", color2: null });
    expect(style.font).toBe("italic");
  });

  it("takes the person's own colour without a coloured role and outside servers", () => {
    const person = { role_ids: ["plain"], name_color: "red" as const };
    expect(nameStyle(person, server).paint).toEqual({
      kind: "own",
      color: "red",
    });
    expect(nameStyle({ name_color: "red", name_font: "bold" })).toEqual({
      font: "bold",
      paint: { kind: "own", color: "red" },
      icon: null,
    });
  });

  it("shows the icon of the highest role with one, whichever role colours the name", () => {
    expect(nameStyle({ role_ids: ["mods", "plain"] }, server).icon).toEqual({
      emoji: "🛡️",
      role: "plain",
    });
    expect(nameStyle({ role_ids: ["regulars", "mods"] }, server).icon).toEqual({
      emoji: "⭐",
      role: "mods",
    });
    expect(nameStyle({ role_ids: ["regulars"] }, server).icon).toBeNull();
  });

  it("draws an offline member plain but in their font", () => {
    expect(
      nameStyle(
        { role_ids: ["mods"], name_font: "light", name_color: "red" },
        server,
        { offline: true },
      ),
    ).toEqual({ ...PLAIN_NAME, font: "light" });
  });

  it("reads a v0.28 payload without the new fields as no style", () => {
    const old = {
      roles: [
        {
          id: "mods",
          server_id: "s",
          name: "mods",
          color: "blue",
          permissions: [],
          position: 0,
          hoist: false,
          mentionable: false,
          created_at: "2026-12-01T00:00:00Z",
        } satisfies ServerRole,
      ],
    };
    expect(nameStyle({ role_ids: ["mods"] }, old)).toEqual({
      font: null,
      paint: { kind: "role", color: "blue", color2: null },
      icon: null,
    });
    expect(nameStyle({})).toEqual(PLAIN_NAME);
  });

  it("ignores a font, colour or second colour this client does not know", () => {
    const newer = {
      roles: [role("r", 0, "blue", { color2: "ochre" as never })],
    };
    expect(nameStyle({ role_ids: ["r"] }, newer).paint).toEqual({
      kind: "role",
      color: "blue",
      color2: null,
    });
    expect(
      nameStyle({ name_font: "wide" as never, name_color: "ochre" as never }),
    ).toEqual(PLAIN_NAME);
  });
});

describe("the server tag (GEL-98)", () => {
  const film = { server_id: "s-film", text: "FILM", emoji: null };

  it("goes with the name, also of someone offline", () => {
    expect(nameStyle({ tag: film }).tag).toEqual(film);
    expect(nameStyle({ tag: film }, null, { offline: true }).tag).toEqual(film);
    expect(nameStyle({ tag: null }).tag).toBeUndefined();
  });

  it("is none for a shape this client cannot show", () => {
    expect(nameStyle({ tag: { text: "FILM" } as never }).tag).toBeUndefined();
  });
});

describe("personalStyles", () => {
  it("styles each person by id, without roles", () => {
    const styles = personalStyles([
      { id: "a", name_color: "teal" },
      { id: "b" },
    ]);
    expect(styles.get("a")?.paint).toEqual({ kind: "own", color: "teal" });
    expect(styles.get("b")).toEqual(PLAIN_NAME);
  });
});
