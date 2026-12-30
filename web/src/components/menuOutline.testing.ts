import type { MenuEntry } from "./rowMenuEntries.ts";

/** A menu in lines: "—" between groups, "▸" before what a submenu or a fold
 * holds, "(•)" and "[x]" for what is on. */
export function menuOutline(entries: readonly MenuEntry[]): string[] {
  return entries.map((entry) => {
    if (entry.kind === "separator") return "—";
    const mark =
      entry.kind === "radio" || ("checked" in entry && entry.kind === "fold")
        ? entry.checked
          ? "(•) "
          : "( ) "
        : entry.kind === "check"
          ? entry.checked
            ? "[x] "
            : "[ ] "
          : "";
    const hint = "hint" in entry && entry.hint ? ` [${entry.hint}]` : "";
    const inside =
      "entries" in entry ? ` ▸ ${menuOutline(entry.entries).join(" | ")}` : "";
    return `${mark}${entry.label}${hint}${inside}`;
  });
}

/** The entry at `path`, by labels, through submenus and folds. */
export function menuEntry(
  entries: readonly MenuEntry[],
  ...path: string[]
): Exclude<MenuEntry, { kind: "separator" }> {
  const [label, ...rest] = path;
  const found = entries.find(
    (entry): entry is Exclude<MenuEntry, { kind: "separator" }> =>
      entry.kind !== "separator" && entry.label === label,
  );
  if (!found) throw new Error(`no entry ${label}`);
  if (rest.length === 0) return found;
  if (!("entries" in found)) throw new Error(`${label} holds nothing`);
  return menuEntry(found.entries, ...rest);
}

/** Chooses the entry at `path`. */
export function choose(entries: readonly MenuEntry[], ...path: string[]): void {
  const entry = menuEntry(entries, ...path);
  if (!("onSelect" in entry)) throw new Error(`${path.join(" ▸ ")} opens`);
  entry.onSelect();
}
