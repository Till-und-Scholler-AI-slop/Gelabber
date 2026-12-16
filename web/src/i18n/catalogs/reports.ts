import { defineCatalog } from "../catalog.ts";

// Reporting a server, a message or a person to the operator (GEL-131): the
// one dialog for all three and its entries in profiles.
export const reports = defineCatalog(
  "reports",
  {
    "action.report": "Melden",
    "title.server": "Server melden",
    "title.message": "Nachricht melden",
    "title.account": "{name} melden",
    "lead.server": "Meldung zu {name}. Sie geht an den Betreiber.",
    "lead.message":
      "Meldung zur Nachricht von {name}. Sie geht an den Betreiber. Er sieht die Nachricht so, wie sie jetzt ist, auch wenn sie später geändert oder gelöscht wird.",
    "lead.account":
      "Meldung zu {name}. Sie geht an den Betreiber. Er sieht das Profil so, wie es jetzt ist.",
    reason: "Grund",
    reasonRequired: "Bitte einen Grund wählen.",
    "reasons.spam": "Spam",
    "reasons.harassment": "Belästigung",
    "reasons.sexual": "Sexuelle Inhalte",
    "reasons.illegal": "Rechtswidrige Inhalte",
    "reasons.other": "Sonstiges",
    details: "Details",
    detailsHint: "Bei „Sonstiges“ nötig. Bis zu 1000 Zeichen.",
    detailsRequired: "Bei „Sonstiges“ bitte kurz beschreiben, worum es geht.",
    submit: "Melden",
    sending: "Wird gesendet…",
    sent: "Danke, die Meldung ist beim Betreiber.",
    done: "Danke, der Betreiber sieht es sich an.",
    "done.block": "{name} blockieren",
  },
  {
    "action.report": "Report",
    "title.server": "Report server",
    "title.message": "Report message",
    "title.account": "Report {name}",
    "lead.server": "Report about {name}. It goes to the operator.",
    "lead.message":
      "Report about a message from {name}. It goes to the operator, who sees the message as it is now, even if it is edited or deleted later.",
    "lead.account":
      "Report about {name}. It goes to the operator, who sees the profile as it is now.",
    reason: "Reason",
    reasonRequired: "Please choose a reason.",
    "reasons.spam": "Spam",
    "reasons.harassment": "Harassment",
    "reasons.sexual": "Sexual content",
    "reasons.illegal": "Illegal content",
    "reasons.other": "Other",
    details: "Details",
    detailsHint: "Required for “Other”. Up to 1,000 characters.",
    detailsRequired: "For “Other”, please describe briefly what it is about.",
    submit: "Report",
    sending: "Sending…",
    sent: "Thank you, the report has reached the operator.",
    done: "Thanks, the operator will look at it.",
    "done.block": "Block {name}",
  },
);
