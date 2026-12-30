// The pages of the server settings: who sees which, in which group, and the
// address each one has. The desktop app has the same ones
// (`server_settings/pages.rs`).

import { isFlagModerator } from "../reports/rules.ts";
import { can } from "../servers/permissions.ts";
import type { Member, ServerDetail } from "../servers/types.ts";

export type ServerSettingsPageId =
  | "offen"
  | "auftritt"
  | "regeln"
  | "emojis"
  | "mitglieder"
  | "rollen"
  | "einladungen"
  | "schutz"
  | "sperren"
  | "protokoll"
  | "verzeichnis"
  | "bots"
  | "statistik"
  | "weitergeben";

type PageGroup = {
  /** `null`: stands on its own, without a heading. */
  id: "server" | "people" | "safety" | "more" | null;
  pages: readonly ServerSettingsPageId[];
};

/** Every page in the list's order. */
export const PAGE_GROUPS: readonly PageGroup[] = [
  { id: null, pages: ["offen"] },
  { id: "server", pages: ["auftritt", "regeln", "emojis"] },
  { id: "people", pages: ["mitglieder", "rollen", "einladungen"] },
  { id: "safety", pages: ["schutz", "sperren", "protokoll"] },
  { id: "more", pages: ["verzeichnis", "bots", "statistik"] },
  { id: null, pages: ["weitergeben"] },
];

const PAGES = PAGE_GROUPS.flatMap((group) => group.pages);

/** The sections of the one long page before v0.34, which notifications and
 * links in messages still name. */
const OLD_SECTIONS: Readonly<Record<string, ServerSettingsPageId>> = {
  beitrittsanfragen: "offen",
  gemeldet: "offen",
  allgemein: "auftritt",
  sicherheit: "schutz",
  integrationen: "bots",
  vorlagen: "weitergeben",
  gefahrenzone: "weitergeben",
};

const PREFIX = "server-settings-";

/** A page's fragment in the address; the ids stay German. */
export const serverSettingsHash = (page: ServerSettingsPageId): string =>
  `${PREFIX}${page}`;

/** The page a fragment names, whether or not the viewer sees it. */
export function pageOfHash(hash: string): ServerSettingsPageId | null {
  if (!hash.startsWith(PREFIX)) return null;
  const id = hash.slice(PREFIX.length);
  return (
    PAGES.find((page) => page === id) ??
    (Object.hasOwn(OLD_SECTIONS, id) ? (OLD_SECTIONS[id] ?? null) : null)
  );
}

/**
 * The pages the caller sees, in the list's order. `manage_server` edits the
 * server; `moderate_members` answers requests to join and bans; flag
 * moderators answer the reports (GEL-136); everyone sees the members. The
 * owner alone hands the server on and lists it, once the instance answered
 * whether it runs a directory (`directory`); switched off, the page only
 * says so (GEL-219).
 */
export function serverSettingsPages(
  server: Pick<ServerDetail, "role" | "permissions">,
  directory: boolean | undefined,
): ServerSettingsPageId[] {
  const manage = can(server, "manage_server");
  const moderate = can(server, "moderate_members");
  const owner = server.role === "owner";
  const shown: Record<ServerSettingsPageId, boolean> = {
    offen: moderate || isFlagModerator(server),
    auftritt: manage,
    regeln: manage,
    emojis: manage,
    mitglieder: true,
    rollen: manage,
    einladungen: manage,
    schutz: manage,
    sperren: moderate,
    protokoll: manage || moderate,
    verzeichnis: owner && directory !== undefined,
    bots: manage,
    statistik: manage,
    weitergeben: owner,
  };
  return PAGES.filter((page) => shown[page]);
}

/** The page to begin with: what waits, else the first that is always the
 * same. */
export function firstPage(
  pages: readonly ServerSettingsPageId[],
  waiting: number,
): ServerSettingsPageId {
  const [first = "mitglieder", second = first] = pages;
  return first === "offen" && waiting === 0 ? second : first;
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
