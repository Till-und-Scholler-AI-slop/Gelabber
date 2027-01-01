import { expect, it } from "vitest";

import type { StatsWeek } from "../servers/types.ts";
import { lastWeekSaid } from "./ServerStats.tsx";

/** The weeks up to the running one, by how many were active in each. */
const said = (...active: (number | null)[]) =>
  lastWeekSaid(
    active.map((active_members) => ({ active_members }) as StatsWeek),
  );

it.each([
  [
    "more than before",
    [10, 14, 3],
    "14 waren letzte Woche aktiv, 4 mehr als in der Woche davor",
  ],
  [
    "fewer than before",
    [14, 10, 3],
    "10 waren letzte Woche aktiv, 4 weniger als in der Woche davor",
  ],
  [
    "as many as before",
    [10, 10, 3],
    "10 waren letzte Woche aktiv, so viele wie in der Woche davor",
  ],
  // A count the server keeps back is told as such, and never compared.
  ["too few to tell", [10, null, 3], "Weniger als 3 waren letzte Woche aktiv"],
  ["after too few to tell", [null, 10, 3], "10 waren letzte Woche aktiv"],
  ["the first full week", [10, 3], "10 waren letzte Woche aktiv"],
  ["the week a server began", [5], "5 waren diese Woche aktiv"],
  ["nobody", [0, 0, 0], "Niemand war letzte Woche aktiv"],
])("says how the last week was: %s", (_case, active, text) => {
  expect(said(...active)).toBe(text);
});
