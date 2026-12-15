import { defineCatalog } from "../catalog.ts";

// The fixed roles and the summaries of a channel's role lists
// (servers/roles.ts), the lock on a limited channel, and why the user does
// not write or speak in one (GEL-92); a role preview's banner and notes
// (GEL-110).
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
    "preview.as": "Vorschau als {role}",
    "preview.end": "Beenden",
    "preview.composer": "Vorschau: Hier wird nichts gesendet.",
    "preview.voice": "Vorschau: Sprachkanäle lassen sich nicht betreten.",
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
    "preview.as": "Preview as {role}",
    "preview.end": "End",
    "preview.composer": "Preview: nothing is sent here.",
    "preview.voice": "Preview: voice channels can’t be joined.",
  },
);
