import { defineCatalog } from "../catalog.ts";

// The fixed roles and the summaries of a channel's role lists
// (servers/roles.ts), the lock on a limited channel, and why the user does
// not write or speak in one (GEL-92).
export const roles = defineCatalog(
  "roles",
  {
    owner: "Inhaber",
    admin: "Administrator",
    base: "Alle Mitglieder",
    ownerOnly: "Nur Inhaber",
    limitedLabel: "Nur für bestimmte Rollen",
    everyoneWhoSees: "Alle, die den Kanal sehen",
    adminsOnly: "Nur Administratoren",
    onlyWrite: "Nur {roles} können hier schreiben.",
    onlyAdminsWrite: "Nur Administratoren können hier schreiben.",
    onlySpeak: "Nur {roles} können hier sprechen.",
    onlyAdminsSpeak: "Nur Administratoren können hier sprechen.",
  },
  {
    owner: "Owner",
    admin: "Administrator",
    base: "All members",
    ownerOnly: "Owner only",
    limitedLabel: "Limited to certain roles",
    everyoneWhoSees: "Everyone who sees the channel",
    adminsOnly: "Administrators only",
    onlyWrite: "Only {roles} can write here.",
    onlyAdminsWrite: "Only administrators can write here.",
    onlySpeak: "Only {roles} can speak here.",
    onlyAdminsSpeak: "Only administrators can speak here.",
  },
);
