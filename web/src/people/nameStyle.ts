// How a person's name is drawn (GEL-82): their own font, the colour of
// their highest coloured role or else their own, and the icon of their
// highest role with one, and the server tag they wear (GEL-98), which only
// messages, the member list and profile cards show (`ServerTagChip`).
// Whether a colour reads in the active theme is the
// theme's to say (`--lr-role-*-name` in theme/model.ts), not this.

import type { NameFont, PersonNameStyle } from "../auth/types.ts";
import { paletteColor, rolesOf } from "../servers/roles.ts";
import type { PaletteColor, ServerDetail } from "../servers/types.ts";
import { serverTag, type ServerTag } from "./serverTag.ts";

export type NamePaint =
  | { kind: "plain" }
  | { kind: "role"; color: PaletteColor; color2: PaletteColor | null }
  | { kind: "own"; color: PaletteColor };

export type NameStyle = {
  font: NameFont | null;
  paint: NamePaint;
  /** Read out as the role's name. */
  icon: { emoji: string; role: string } | null;
  tag?: ServerTag | undefined;
};

/** The fonts "Schrift des Namens" offers after "Standard". */
export const NAME_FONTS: readonly NameFont[] = ["italic", "bold", "light"];

export const PLAIN_NAME: NameStyle = {
  font: null,
  paint: { kind: "plain" },
  icon: null,
};

/** Someone whose name is drawn; `role_ids` on a server. */
export type StyledPerson = PersonNameStyle & {
  role_ids?: readonly string[];
};

/** A font this client knows, or `null`: one a newer server knows shows as
 * "Standard". */
export function nameFont(value: string | null | undefined): NameFont | null {
  return NAME_FONTS.find((font) => font === value) ?? null;
}

/**
 * The style of `person`'s name: on `server` their highest role with a
 * colour gives it, with its gradient; elsewhere, or with no coloured role,
 * their own colour. The font is always their own. `offline` (the member
 * list) keeps only the font and the tag.
 */
export function nameStyle(
  person: StyledPerson,
  server: Pick<ServerDetail, "roles"> | null = null,
  { offline = false }: { offline?: boolean } = {},
): NameStyle {
  const font = nameFont(person.name_font);
  const tag = serverTag(person.tag) ?? undefined;
  if (offline) return { ...PLAIN_NAME, font, tag };
  const roles = server
    ? rolesOf({ role_ids: person.role_ids ?? [] }, server)
    : [];
  const iconRole = roles.find((role) => role.icon);
  const icon = iconRole?.icon
    ? { emoji: iconRole.icon, role: iconRole.name }
    : null;
  for (const role of roles) {
    const color = paletteColor(role.color);
    if (!color) continue;
    const color2 = paletteColor(role.color2);
    return {
      font,
      paint: { kind: "role", color, color2: color2 === color ? null : color2 },
      icon,
      tag,
    };
  }
  const own = paletteColor(person.name_color);
  return {
    font,
    paint: own ? { kind: "own", color: own } : PLAIN_NAME.paint,
    icon,
    tag,
  };
}

/** How each of `people` is drawn outside servers (a DM, a group), by id. */
export function personalStyles(
  people: readonly (PersonNameStyle & { id: string })[],
): Map<string, NameStyle> {
  return new Map(people.map((person) => [person.id, nameStyle(person)]));
}
