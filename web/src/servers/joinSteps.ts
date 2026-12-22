// What a new member is asked right after joining, one step at a time in the
// order of `joinStep`. The server remembers which are open, so each shows
// once per membership, on whichever device comes first.

import { selfAssignableRoles } from "./roles.ts";
import type { ServerDetail } from "./types.ts";

export type JoinStep = "rules" | "roles";

/** The step to show now, or `null` when none is open. "Rollen wählen"
 * (GEL-163) waits until the rules (GEL-160) are accepted, and for a server
 * that has roles to choose. */
export function joinStep(
  server: Pick<ServerDetail, "needs_rules" | "role_choice" | "roles">,
): JoinStep | null {
  if (server.needs_rules) return "rules";
  return server.role_choice && selfAssignableRoles(server).length > 0
    ? "roles"
    : null;
}
