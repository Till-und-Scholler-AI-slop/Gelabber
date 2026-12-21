// Picking people in "Neue Nachricht" and "Freunde hinzufügen" (GEL-311):
// one person opens a direct message, two or more friends make a group.

import { GROUP_MEMBER_LIMIT } from "./types.ts";

/** Friends a new group may start with besides its creator. */
export const GROUP_PICK_MAX = GROUP_MEMBER_LIMIT - 1;

export type Pickable = { id: string; friend: boolean };

/**
 * The picks after choosing `person`: one already picked is taken back. Only
 * friends go together, at most `max`; anyone else is picked alone, and
 * replaces a pick of one, but not two or more friends picked for a group.
 */
export function togglePick<T extends Pickable>(
  picked: readonly T[],
  person: T,
  max: number = GROUP_PICK_MAX,
): readonly T[] {
  if (picked.some((one) => one.id === person.id))
    return picked.filter((one) => one.id !== person.id);
  if (!pickable(picked, person, max)) return picked;
  if (!person.friend || picked.some((one) => !one.friend)) return [person];
  return [...picked, person];
}

/** Whether choosing `person`, not picked yet, changes the picks. */
export function pickable(
  picked: readonly Pickable[],
  person: Pickable,
  max: number = GROUP_PICK_MAX,
): boolean {
  const friends = picked.every((one) => one.friend);
  if (!person.friend) return !friends || picked.length < 2;
  return !friends || picked.length < max;
}
