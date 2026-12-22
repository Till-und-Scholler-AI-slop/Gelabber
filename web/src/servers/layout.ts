// A server's structure on its own (GEL-142), as starter layouts and template
// links carry it (`backend/api/src/servers/layout.rs`).

import { starterName } from "./starterNames.ts";
import type { Layout } from "./types.ts";

type Group = {
  /** `null` for the channels without a category, which come first. */
  category: Layout["categories"][number] | null;
  channels: Layout["channels"];
};

/** The channels under their categories, in the order of the sidebar. */
export function layoutGroups(layout: Layout): Group[] {
  const inCategory = (place: number | null) =>
    layout.channels.filter((channel) => channel.category === place);
  const loose = inCategory(null);
  return [
    ...(loose.length > 0 ? [{ category: null, channels: loose }] : []),
    ...layout.categories.map((category, place) => ({
      category,
      channels: inCategory(place),
    })),
  ];
}

/** The names of what not every member sees, in the order of the sidebar: a
 * template link shows them to whoever has it. */
export function limitedNames(layout: Layout): string[] {
  return layoutGroups(layout)
    .flatMap(({ category, channels }) => [
      ...(category ? [category] : []),
      ...channels,
    ])
    .filter((place) => place.seen_by !== null)
    .map((place) => starterName(place.name, place.starter_key));
}
