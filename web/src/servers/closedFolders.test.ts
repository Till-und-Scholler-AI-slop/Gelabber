import { afterEach, expect, it } from "vitest";

import {
  closedFolders,
  toggleFolder,
  useClosedFolders,
} from "./closedFolders.ts";

afterEach(() => useClosedFolders.setState({ byUser: {} }));

const closed = (user: string) =>
  closedFolders(useClosedFolders.getState(), user);

it("closes and opens per account", () => {
  toggleFolder("ada", "f1", ["f1", "f2"]);
  toggleFolder("ada", "f2", ["f1", "f2"]);
  expect(closed("ada")).toEqual(["f1", "f2"]);
  expect(closed("bob")).toEqual([]);
  toggleFolder("ada", "f1", ["f1", "f2"]);
  expect(closed("ada")).toEqual(["f2"]);
});

it("forgets a folder that is gone", () => {
  toggleFolder("ada", "f1", ["f1", "f2"]);
  toggleFolder("ada", "f2", ["f2"]);
  expect(closed("ada")).toEqual(["f2"]);
});
