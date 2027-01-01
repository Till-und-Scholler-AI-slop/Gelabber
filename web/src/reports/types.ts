// What can be reported to the operator (GEL-131): a server, a message, or
// a person; and what a message flagged to a server's moderators is
// (GEL-136).

import type { MessageReportSnapshot } from "../operator/types.ts";

/** The reasons every report route takes, in the order the dialog lists them. */
export type ReportReason =
  "spam" | "harassment" | "sexual" | "illegal" | "other";

export type ReportInput = {
  reason: ReportReason;
  /** Required for `other`. */
  details?: string;
};

/** What a report is about, with what the dialog names it by. A message goes
 * to whom the reporter chooses of `to`: the operator, or the moderators of
 * its server (a flag). */
export type ReportTarget =
  | { kind: "server"; id: string; name: string }
  | {
      kind: "message";
      id: string;
      author: ReportedPerson;
      excerpt: string;
      /** Who can be told, the first one chosen. */
      to: readonly ReportTo[];
    }
  | {
      kind: "account";
      id: string;
      name: string;
      /** The server their profile was seen in (GEL-94): the report keeps
       * what they show there too. */
      server?: string | undefined;
    };

export type ReportTo = "moderators" | "operator";

export type ReportedPerson = { id: string; name: string };

/** An open flag, as `GET /api/servers/{id}/flags` lists it. */
export type Flag = {
  id: string;
  message_id: string;
  channel_id: string;
  /** `null` once the reporting account is gone. */
  reporter: ReportedPerson | null;
  reason: ReportReason;
  details: string;
  created_at: string;
  /** `false` once the message was deleted; the snapshot stays. */
  message_exists: boolean;
  snapshot: MessageReportSnapshot;
};

export type FlagPage = { total: number; flags: Flag[] };

/** What a reporter's "handled" notice is about. */
export type NoticeTargetKind = "server" | "message" | "account";

/** "Deine Meldung zu … wurde bearbeitet.", until dismissed. */
export type ReportNotice = {
  id: string;
  target_kind: NoticeTargetKind;
  target_name: string;
  created_at: string;
};
