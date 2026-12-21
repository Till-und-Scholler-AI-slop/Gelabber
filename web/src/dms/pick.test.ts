// GEL-311: "Neue Nachricht" picks one person for a DM, or two to nine
// friends for a group; someone who is not a friend goes alone.
import { describe, expect, it } from "vitest";

import { GROUP_PICK_MAX, pickable, togglePick } from "./pick.ts";

const friend = (id: string) => ({ id, friend: true });
const stranger = (id: string) => ({ id, friend: false });
const ids = (picked: readonly { id: string }[]) => picked.map((one) => one.id);

describe("picking people for a new message", () => {
  it("adds friends up to nine and takes one back when picked again", () => {
    let picked: readonly { id: string; friend: boolean }[] = [];
    for (let n = 1; n <= GROUP_PICK_MAX + 1; n++)
      picked = togglePick(picked, friend(`f${n}`));
    expect(GROUP_PICK_MAX).toBe(9);
    expect(picked).toHaveLength(9);
    expect(pickable(picked, friend("f10"))).toBe(false);
    picked = togglePick(picked, friend("f3"));
    expect(ids(picked)).not.toContain("f3");
    expect(pickable(picked, friend("f10"))).toBe(true);
  });

  it("picks someone who is not a friend alone", () => {
    expect(ids(togglePick([friend("a")], stranger("s")))).toEqual(["s"]);
    expect(ids(togglePick([stranger("s")], friend("a")))).toEqual(["a"]);
    // A group being picked is not thrown away for them.
    const two = [friend("a"), friend("b")];
    expect(pickable(two, stranger("s"))).toBe(false);
    expect(togglePick(two, stranger("s"))).toBe(two);
  });
});
