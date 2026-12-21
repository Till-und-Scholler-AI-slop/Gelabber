// A conversation's own entries in its row's menu (GEL-282), after its
// notification entries (RowMenu.tsx `NotificationRowMenu`'s `extra`).
import type { MenuEntry } from "../components/rowMenuEntries.ts";
import { translate } from "../i18n/catalog.ts";
import { dms } from "../i18n/catalogs/dms.ts";
import type { DirectMessage, Group } from "./types.ts";

export type DmMenuActions = {
  /** `true` pins it, `false` lets it go. */
  pin: (pin: boolean) => void;
  close: () => void;
  /** A group's instead of `close` (GEL-311). */
  leave: () => void;
};

/**
 * "Anheften", or "Lösen" while pinned, and "Unterhaltung schließen". A
 * message request is declined instead of closed, so it has no close. A
 * group cannot be closed, only left (GEL-311): "Gruppe verlassen".
 */
export function dmEntries(
  dm:
    | Pick<DirectMessage, "kind" | "pinned_at" | "request">
    | Pick<Group, "kind" | "pinned_at">,
  actions: DmMenuActions,
): MenuEntry[] {
  const pinned = dm.pinned_at !== undefined;
  const entries: MenuEntry[] = [
    {
      kind: "item",
      label: translate(dms, pinned ? "row.unpin" : "row.pin"),
      icon: "pin",
      onSelect: () => actions.pin(!pinned),
    },
  ];
  if (dm.kind === "group")
    entries.push({
      kind: "item",
      label: translate(dms, "group.leave"),
      icon: "arrow-right",
      danger: true,
      onSelect: actions.leave,
    });
  else if (!dm.request)
    entries.push({
      kind: "item",
      label: translate(dms, "row.close"),
      icon: "close",
      onSelect: actions.close,
    });
  return entries;
}
