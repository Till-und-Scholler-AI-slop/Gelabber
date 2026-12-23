// The sections of the server settings page, the one place that decides who
// sees which (mirrored natively in `server_settings/mod.rs`). Later packages
// add their line here.

import { isFlagModerator } from "../reports/rules.ts";
import { can } from "../servers/permissions.ts";
import type { Member, Server, ServerDetail } from "../servers/types.ts";

export type SectionId =
  | "allgemein"
  | "regeln"
  | "emojis"
  | "rollen"
  | "bots"
  | "integrationen"
  | "einladungen"
  | "sicherheit"
  | "vorlagen"
  | "statistik"
  | "mitglieder"
  | "sperren"
  | "protokoll"
  | "gefahrenzone"
  | "verzeichnis"
  | "gemeldet";

/**
 * The sections the caller sees, in page order. `manage_server` edits the
 * server, its rules (Regeln, GEL-160) and its spam limits (Sicherheit,
 * GEL-154); `moderate_members` kicks, bans and so sees the ban list; either
 * reads the audit log (Protokoll, GEL-140); everyone sees the server's own
 * emoji (GEL-349) and the members, and can leave. The template link
 * (Vorlagen, GEL-142) is the owner's alone.
 * The owner (the listing) and `moderate_members` (the join requests) see
 * Verzeichnis, after Vorlagen, once the instance answered whether it runs a
 * directory: switched off, the section says so (GEL-219) and keeps the
 * requests. `directory` is that answer, `undefined` while unknown or after a
 * failed check. Flag moderators (`moderate_members` or `manage_messages`) see
 * the flagged messages after it (GEL-136). `manage_server` also sees the
 * bots (GEL-292), after the roles they get, the webhooks (Integrationen,
 * GEL-337) and the statistics (GEL-288). A v0.31 server has none of them: its
 * members do not say whether they are a bot, and it names neither webhooks nor
 * a start of its statistics (remove in v0.33).
 */
export function serverSettingsSections(
  server: Pick<
    ServerDetail,
    "role" | "permissions" | "members" | "stats_since" | "webhooks"
  >,
  directory: boolean | undefined,
): SectionId[] {
  const manage = can(server, "manage_server");
  const moderate = can(server, "moderate_members");
  return [
    ...(manage ? (["allgemein", "regeln"] as const) : []),
    "emojis",
    ...(manage ? (["rollen"] as const) : []),
    ...(manage && server.members.some((member) => member.bot !== undefined)
      ? (["bots"] as const)
      : []),
    ...(manage && server.webhooks ? (["integrationen"] as const) : []),
    ...(manage ? (["einladungen", "sicherheit"] as const) : []),
    ...(server.role === "owner" ? (["vorlagen"] as const) : []),
    ...(directory !== undefined && moderate ? (["verzeichnis"] as const) : []),
    ...(isFlagModerator(server) ? (["gemeldet"] as const) : []),
    ...(manage && server.stats_since !== undefined
      ? (["statistik"] as const)
      : []),
    "mitglieder",
    ...(moderate ? (["sperren"] as const) : []),
    ...(manage || moderate ? (["protokoll"] as const) : []),
    "gefahrenzone",
  ];
}

/** A row of Gefahrenzone, top to bottom. */
export type DangerRow = "transfer" | "delete" | "leave";

/** The owner hands the server on (#519) or deletes it; everyone else
 * leaves. */
export function dangerRows(server: Pick<Server, "role">): DangerRow[] {
  return server.role === "owner" ? ["transfer", "delete"] : ["leave"];
}

/** Whether the server can be handed to `member`: not to its owner, nor to a
 * deactivated account or a bot, which the API refuses. */
export function canReceive(
  server: Pick<ServerDetail, "owner_id">,
  member: Pick<Member, "user_id" | "deactivated" | "bot">,
): boolean {
  return (
    member.user_id !== server.owner_id && !member.deactivated && !member.bot
  );
}

/** Who the server can be handed to. */
export function transferCandidates(
  server: Pick<ServerDetail, "owner_id" | "members">,
): Member[] {
  return server.members.filter((member) => canReceive(server, member));
}
