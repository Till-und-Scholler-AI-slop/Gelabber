import { can } from "./permissions.ts";
import { peopleCount } from "./roles.ts";
import type { ServerDetail } from "./types.ts";

/** Whether the start of a channel offers "Leute einladen" (GEL-103): it has
 * no messages, nobody but the user is in the server, and they may invite. */
export function startInvites(
  server: Pick<ServerDetail, "role" | "permissions" | "members">,
  empty: boolean,
): boolean {
  return empty && peopleCount(server) === 1 && can(server, "create_invites");
}
