// What can be reported to the operator (GEL-131): a server from the
// directory, a message, or a person.

/** The reasons every report route takes, in the order the dialog lists them. */
export type ReportReason =
  "spam" | "harassment" | "sexual" | "illegal" | "other";

export type ReportInput = {
  reason: ReportReason;
  /** Required for `other`. */
  details?: string;
};

/** What a report is about, with what the dialog names it by. */
export type ReportTarget =
  | { kind: "server"; id: string; name: string }
  | { kind: "message"; id: string; author: ReportedPerson }
  | { kind: "account"; id: string; name: string };

export type ReportedPerson = { id: string; name: string };

/** The person the reporter may block afterwards; none for a server. */
export function reportedPerson(target: ReportTarget): ReportedPerson | null {
  switch (target.kind) {
    case "server":
      return null;
    case "message":
      return target.author;
    case "account":
      return { id: target.id, name: target.name };
  }
}
