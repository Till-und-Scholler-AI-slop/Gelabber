import { afterEach, expect, it } from "vitest";

import {
  collapsedIn,
  toggleCategory,
  useCollapsedCategories,
} from "./collapsedCategories.ts";

afterEach(() => useCollapsedCategories.setState({ byUser: {} }));

const folded = (user: string, server: string) =>
  collapsedIn(useCollapsedCategories.getState(), user, server);
const categories = [{ id: "a" }, { id: "b" }];

it("folds and unfolds per account and server", () => {
  toggleCategory("ada", "s1", "a", categories);
  toggleCategory("ada", "s1", "b", categories);
  expect(folded("ada", "s1")).toEqual(["a", "b"]);
  expect(folded("ada", "s2")).toEqual([]);
  expect(folded("bob", "s1")).toEqual([]);
  toggleCategory("ada", "s1", "a", categories);
  expect(folded("ada", "s1")).toEqual(["b"]);
});

it("forgets a category that was deleted", () => {
  toggleCategory("ada", "s1", "a", categories);
  toggleCategory("ada", "s1", "b", [{ id: "b" }]);
  expect(folded("ada", "s1")).toEqual(["b"]);
});
