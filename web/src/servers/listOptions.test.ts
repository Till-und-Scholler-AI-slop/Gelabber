import { afterEach, expect, it } from "vitest";

import {
  changeListOptions,
  listOptionsIn,
  steppedPin,
  togglePin,
  useStoredListOptions,
  withPinMoved,
} from "./listOptions.ts";

afterEach(() => useStoredListOptions.setState({ byUser: {} }));

const options = (user: string, server: string) =>
  listOptionsIn(useStoredListOptions.getState(), user, server);

it("keeps the options per account and server", () => {
  changeListOptions("ada", "s1", () => ({ hideMuted: true }));
  togglePin("ada", "s1", "a");
  togglePin("ada", "s1", "b");
  expect(options("ada", "s1")).toEqual({
    hideMuted: true,
    avatarsOnly: false,
    pinned: ["a", "b"],
  });
  const untouched = { hideMuted: false, avatarsOnly: false, pinned: [] };
  expect(options("ada", "s2")).toEqual(untouched);
  expect(options("bob", "s1")).toEqual(untouched);
  togglePin("ada", "s1", "a");
  expect(options("ada", "s1").pinned).toEqual(["b"]);
});

it("steps a pin among those the list shows, whatever stands between", () => {
  // "gone" is pinned, but the user does not see it now.
  const pinned = ["a", "gone", "b", "c"];
  const shown = ["a", "b", "c"];
  const step = (id: string, by: 1 | -1) => {
    const move = steppedPin(shown, id, by);
    return (
      move && withPinMoved(pinned, move).filter((other) => other !== "gone")
    );
  };
  expect(step("b", -1)).toEqual(["b", "a", "c"]);
  expect(step("a", 1)).toEqual(["b", "a", "c"]);
  expect(step("c", -1)).toEqual(["a", "c", "b"]);
  expect(step("a", -1)).toBeNull();
  expect(step("c", 1)).toBeNull();
  expect(withPinMoved(pinned, steppedPin(shown, "a", 1)!)).toContain("gone");
});
