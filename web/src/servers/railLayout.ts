// How the servers stand on the rail: their order (GEL-189) and the folders
// that group them (GEL-192), as pure functions. The server list carries both:
// it comes in order, and each server names its folder. The native app does
// the same (desktop/client `rail.rs`).

import { translate } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { formatList } from "../i18n/format.ts";
import type { RailFolder, Server } from "./types.ts";

/** What `PUT /users/me/rail` takes, top to bottom. */
export type RailLayout = readonly LayoutItem[];
export type LayoutItem = { server: string } | { folder: LayoutFolder };
type LayoutFolder = RailFolder & { servers: readonly string[] };

/** Where something goes: in the folder (`null`: on the rail itself), before
 * the server or folder `before`, or last. */
export type RailPlace = { folder: string | null; before: string | null };

/** The longest name of a folder, in characters. */
export const FOLDER_NAME_MAX = 32;

const idOf = (item: LayoutItem) =>
  "server" in item ? item.server : item.folder.id;

/** The layout without folders of fewer than two servers: what is left of
 * one stands in its place, as the server keeps it. */
function dissolved(layout: RailLayout): RailLayout {
  return layout.flatMap((item) =>
    "folder" in item && item.folder.servers.length < 2
      ? item.folder.servers.map((server) => ({ server }))
      : [item],
  );
}

export function layoutOf(servers: readonly Server[]): RailLayout {
  const layout: LayoutItem[] = [];
  const folders = new Map<string, string[]>();
  for (const { id, rail_folder: folder } of servers) {
    const inside = folder ? folders.get(folder.id) : undefined;
    if (inside) inside.push(id);
    else if (folder) {
      const first = [id];
      folders.set(folder.id, first);
      layout.push({ folder: { ...folder, servers: first } });
    } else layout.push({ server: id });
  }
  return dissolved(layout);
}

/** The servers as `layout` arranges them; one it leaves out follows after
 * them, in no folder, as the server keeps it. */
export function arranged(
  servers: readonly Server[],
  layout: RailLayout,
): Server[] {
  const byId = new Map(servers.map((server) => [server.id, server]));
  const take = (id: string, rail_folder: RailFolder | null): Server[] => {
    const server = byId.get(id);
    byId.delete(id);
    return server ? [{ ...server, rail_folder }] : [];
  };
  const listed = layout.flatMap((item) => {
    if ("server" in item) return take(item.server, null);
    const { servers: inside, ...folder } = item.folder;
    return inside.flatMap((id) => take(id, folder));
  });
  return [
    ...listed,
    ...[...byId.values()].map((server) => ({ ...server, rail_folder: null })),
  ];
}

export function folderIn(
  layout: RailLayout,
  id: string,
): LayoutFolder | undefined {
  for (const item of layout)
    if ("folder" in item && item.folder.id === id) return item.folder;
  return undefined;
}

/** The folder the server is in. */
export function folderOf(
  layout: RailLayout,
  server: string,
): LayoutFolder | undefined {
  for (const item of layout)
    if ("folder" in item && item.folder.servers.includes(server))
      return item.folder;
  return undefined;
}

/** What stands beside the server or folder `id`, itself included: the
 * servers of its folder, or the servers and folders on the rail itself. */
export function siblings(layout: RailLayout, id: string): readonly string[] {
  return folderOf(layout, id)?.servers ?? layout.map(idOf);
}

/** The layout without `id`; a folder stays however few it holds then. */
const without = (layout: RailLayout, id: string): RailLayout =>
  layout.flatMap<LayoutItem>((item) =>
    idOf(item) === id
      ? []
      : "server" in item
        ? [item]
        : [
            {
              folder: {
                ...item.folder,
                servers: item.folder.servers.filter((server) => server !== id),
              },
            },
          ],
  );

/** `items` with `item` before the one `before` names, or last. */
function inserted<T>(
  items: readonly T[],
  item: T,
  before: string | null,
  id: (item: T) => string,
): T[] {
  const at = items.findIndex((other) => id(other) === before);
  return at < 0
    ? [...items, item]
    : [...items.slice(0, at), item, ...items.slice(at)];
}

/** Moves the server or folder `id` to `place`. A folder goes in no folder. */
export function movedTo(
  layout: RailLayout,
  id: string,
  { folder, before }: RailPlace,
): RailLayout {
  const own = folderIn(layout, id);
  if (folder !== null && (own || !folderIn(layout, folder))) return layout;
  if (before === id) return layout;
  const rest = without(layout, id);
  if (folder === null)
    return dissolved(
      inserted(rest, own ? { folder: own } : { server: id }, before, idOf),
    );
  return dissolved(
    rest.map((item) =>
      "folder" in item && item.folder.id === folder
        ? {
            folder: {
              ...item.folder,
              servers: inserted(item.folder.servers, id, before, (x) => x),
            },
          }
        : item,
    ),
  );
}

/** Moves the server or folder `id` one step along its siblings; at the end
 * it stays. */
export function stepped(
  layout: RailLayout,
  id: string,
  step: 1 | -1,
): RailLayout {
  const beside = siblings(layout, id);
  const at = beside.indexOf(id);
  const to = at + step;
  if (at < 0 || to < 0 || to >= beside.length) return layout;
  return movedTo(layout, id, {
    folder: folderOf(layout, id)?.id ?? null,
    before: beside[step < 0 ? to : to + 1] ?? null,
  });
}

/** A new folder with `servers`, where the first of them stood. */
export function grouped(
  layout: RailLayout,
  folder: RailFolder,
  servers: readonly string[],
): RailLayout {
  const [first] = servers;
  if (first === undefined) return layout;
  const stood = folderOf(layout, first)?.id ?? first;
  const at = layout.findIndex((item) => idOf(item) === stood);
  const made = { folder: { ...folder, servers: [...servers] } };
  const outside = (items: RailLayout) => servers.reduce(without, items);
  // From a folder of its own, the first one leaves it upwards.
  return dissolved([
    ...outside(layout.slice(0, at)),
    made,
    ...outside(layout.slice(at)),
  ]);
}

/** Takes the server out of its folder, to right after it. */
export function takenOut(layout: RailLayout, server: string): RailLayout {
  const folder = folderOf(layout, server);
  if (!folder) return layout;
  const ids = layout.map(idOf);
  return movedTo(layout, server, {
    folder: null,
    before: ids[ids.indexOf(folder.id) + 1] ?? null,
  });
}

/** The folder's servers in its place. */
export function ungrouped(layout: RailLayout, folder: string): RailLayout {
  return layout.flatMap((item) =>
    "folder" in item && item.folder.id === folder
      ? item.folder.servers.map((server) => ({ server }))
      : [item],
  );
}

/** The folder with another name or colour. */
export function relabelled(
  layout: RailLayout,
  id: string,
  look: Partial<Pick<RailFolder, "name" | "color">>,
): RailLayout {
  return layout.map((item) =>
    "folder" in item && item.folder.id === id
      ? { folder: { ...item.folder, ...look } }
      : item,
  );
}

export function sameLayout(a: RailLayout, b: RailLayout): boolean {
  const flat = (layout: RailLayout) =>
    layout.map((item) =>
      "server" in item
        ? item.server
        : [
            item.folder.id,
            item.folder.name,
            item.folder.color,
            item.folder.servers,
          ],
    );
  return JSON.stringify(flat(a)) === JSON.stringify(flat(b));
}

/** What the folder is called: its name, or those of its servers, "Spiele,
 * Familie und 2 weitere". */
export function folderLabel(
  folder: Pick<RailFolder, "name">,
  servers: readonly Pick<Server, "name">[],
): string {
  if (folder.name) return folder.name;
  const names = servers.map((server) => server.name);
  return names.length <= 3
    ? formatList(names)
    : translate(shell, "railFolder.unnamed", {
        names: names.slice(0, 2).join(", "),
        count: names.length - 2,
      });
}

/** A row of the rail: a server's tile, `folder` naming the open folder it
 * stands in, or a folder's, whose servers have rows of their own while it is
 * open. `id` is the server's or the folder's. */
export type RailRow =
  | { id: string; server: Server; folder: string | null }
  | { id: string; group: RailGroup };
export type RailGroup = {
  folder: RailFolder;
  servers: Server[];
  open: boolean;
};

export function railRows(
  servers: readonly Server[],
  closed: readonly string[],
): RailRow[] {
  const byId = new Map(servers.map((server) => [server.id, server]));
  const row = (id: string, folder: string | null): RailRow[] => {
    const server = byId.get(id);
    return server ? [{ id, server, folder }] : [];
  };
  return layoutOf(servers).flatMap((item) => {
    if ("server" in item) return row(item.server, null);
    const { servers: inside, ...folder } = item.folder;
    const open = !closed.includes(folder.id);
    const group = {
      folder,
      open,
      servers: inside.flatMap((id) => byId.get(id) ?? []),
    };
    return [
      { id: folder.id, group },
      ...(open ? inside.flatMap((id) => row(id, folder.id)) : []),
    ];
  });
}

/** Where a carried tile would go: into the gap over the row `gap`, or onto
 * the tile of the row `onto`. */
export type RailDrop =
  { gap: number; place: RailPlace } | { onto: number; target: DropTarget };
type DropTarget = { folder: string } | { server: string };

/**
 * Where the tile `id` goes when it is let go `y` rows under the top of the
 * first row. The middle half of a tile takes a server in: a folder adds it,
 * a server on the rail itself makes a folder of the two. The rest is the gap
 * beside it. Under a folder's last server the gap is two places: over the
 * line the last in the folder, under it the next on the rail.
 */
export function dropAt(
  rows: readonly RailRow[],
  id: string,
  y: number,
): RailDrop {
  const onRail = (row: RailRow) => "group" in row || row.folder === null;
  const dragged = rows.find((row) => row.id === id);
  if (dragged && "group" in dragged) {
    const gaps = [
      ...rows.flatMap((row, index) => (onRail(row) ? [index] : [])),
      rows.length,
    ];
    const gap = gaps.reduce((best, next) =>
      Math.abs(next - y) < Math.abs(best - y) ? next : best,
    );
    return { gap, place: { folder: null, before: rows[gap]?.id ?? null } };
  }
  const at = Math.min(Math.max(Math.floor(y), 0), rows.length - 1);
  const row = rows[at];
  if (!row || y >= rows.length)
    return { gap: rows.length, place: { folder: null, before: null } };
  const within = y - at;
  if (within > 0.25 && within < 0.75 && row.id !== id) {
    if ("group" in row) {
      if (dragged?.folder !== row.id)
        return { onto: at, target: { folder: row.id } };
    } else if (row.folder === null)
      return { onto: at, target: { server: row.id } };
  }
  if (within < 0.5)
    return {
      gap: at,
      place: { folder: "group" in row ? null : row.folder, before: row.id },
    };
  const next = rows[at + 1];
  const inside = "group" in row ? (row.group.open ? row.id : null) : row.folder;
  const follows =
    next && (inside === null || (!("group" in next) && next.folder === inside));
  return {
    gap: at + 1,
    place: { folder: inside, before: follows ? next.id : null },
  };
}

/** The layout once the tile `id` is let go; `fresh` is the folder a server
 * dropped on another one makes. */
export function dropped(
  layout: RailLayout,
  id: string,
  drop: RailDrop,
  fresh: RailFolder,
): RailLayout {
  if ("place" in drop) return movedTo(layout, id, drop.place);
  return "folder" in drop.target
    ? movedTo(layout, id, { folder: drop.target.folder, before: null })
    : grouped(layout, fresh, [drop.target.server, id]);
}
