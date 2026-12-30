import { expect, it } from "vitest";

import { ALL_PERMISSIONS } from "../servers/permissions.ts";
import { PERMISSION_GROUPS } from "./RolePermissions.tsx";

it("has a switch for every permission, in one group each", () => {
  const shown = PERMISSION_GROUPS.flatMap(({ permissions }) => [
    ...permissions,
  ]);
  expect(shown.toSorted()).toEqual(ALL_PERMISSIONS.toSorted());
});
