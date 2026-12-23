// What `/api/operator/*` serves (backend/api/src/operator), the instance
// operators' area "Betrieb" (v0.10, #517).

import type { EntryContext, FeedbackKind } from "../feedback/types.ts";
import type { NoticeKind } from "../notice/notice.ts";
import type { ServerProfile } from "../servers/types.ts";

export type RegistrationMode = "open" | "invitation";

/** `GET /api/operator`: the area's bootstrap and the reports badge. */
export type OperatorOverview = {
  registration: RegistrationMode;
  /** Account mail is configured, so an invitation can be mailed. */
  mail: boolean;
  /** The newest mail the API handed to the relay failed (GEL-40). */
  mail_failing: boolean;
  open_reports: number;
  /** Feedback entries with status `open`. */
  open_feedback: number;
  /** What the API warned about its configuration at start (GEL-172). */
  warnings: StartupWarning[];
} & OperatorPreferences;

/** A configuration warning the API logged at start. */
export type StartupWarning = {
  /** The log line as written; it may name hosts. */
  text: string;
  /** Where the docs explain it: a path in the repository with an anchor,
   * `deploy/README.md#minio-user`. */
  docs: string;
};

/** What an operator set for themselves. */
export type OperatorPreferences = {
  /** A mail per new report. */
  report_mail: boolean;
  /** The badge "Betreiber" on their profile card (GEL-106). */
  profile_badge: boolean;
};

export type Person = { id: string; name: string };

/** A list page: 50 rows from `offset`, and how many match in all. */
export type Page = { total: number };

// ---------------------------------------------------------------------------
// Konten

/** `deactivated`: by its owner, until they sign in again (GEL-287); a
 * disabled account is `disabled` either way. */
export type AccountStatus =
  "active" | "pending" | "unconfirmed" | "disabled" | "deactivated";
/**
 * `unconfirmed`: every address not confirmed yet, pending ones included.
 * `due`: accounts the retention rule deletes (GEL-183).
 */
export type AccountFilter =
  "all" | "disabled" | "deactivated" | "pending" | "unconfirmed" | "due";

export type Account = {
  id: string;
  name: string;
  email: string;
  avatar_url: string | null;
  created_at: string;
  /**
   * `pending`: registered, address not confirmed yet. `unconfirmed`:
   * registered while the instance sent no mail and never confirmed; with
   * mail on now, it cannot sign in until it is.
   */
  status: AccountStatus;
  /** Whether the address is confirmed, also while mail is off. */
  email_verified: boolean;
  disabled_at: string | null;
  disabled_reason: string | null;
  /** When the disabling ends on its own (GEL-176). */
  disabled_until: string | null;
  /** Named in `API_OPERATOR_EMAILS`; cannot be disabled here. */
  operator: boolean;
  /** Two-factor sign-in is on (GEL-258). */
  two_factor: boolean;
  owned_servers: number;
  /** Every server the account is a member of, its own included. */
  member_servers: number;
  live_sessions: number;
  /**
   * The day (`YYYY-MM-DD`) the retention rule deletes the unused account;
   * `null` while none is set or the rule is off.
   */
  deletion_due_on: string | null;
  /** How many official messages the operators sent it (GEL-191). */
  messages_sent: number;
};

/** An official message as the operators see it (GEL-191). */
export type OperatorMessageSent = {
  id: string;
  /** Markdown, as in messages. */
  content: string;
  created_at: string;
  /** The operator's address, or `system`. */
  sent_by: string;
};

export type AccountPage = Page & { accounts: Account[] };

export type AccountQuery = {
  q?: string;
  filter?: AccountFilter;
  offset?: number;
};

// ---------------------------------------------------------------------------
// Server

/** `listed` while the owner shows it in the directory (discovery's
 * `server_listings`), `delisted` while an operator took it out. */
export type DirectoryState = "off" | "listed" | "delisted";
export type ServerFilter = "all" | "listed" | "reported" | "blocked";

export type ServerAdmin = {
  id: string;
  name: string;
  icon_url: string | null;
  created_at: string;
  owner: Person & { email: string };
  members: number;
  /** Attachments of sent messages; icons and previews are not counted. */
  storage_bytes: number;
  directory: DirectoryState;
  open_reports: number;
  blocked_at: string | null;
  blocked_reason: string | null;
  /** When a block or a delisting ends on its own, and why the server was
   * delisted (GEL-176). */
  blocked_until: string | null;
  delisted_reason: string | null;
  delisted_until: string | null;
};

export type ServerAdminPage = Page & { servers: ServerAdmin[] };

/** Blocking or delisting a server, disabling an account (GEL-176): the
 * reason is required, 1 to 500 characters; `until` is RFC 3339 in UTC, or
 * `null` for no end. `message`: the notice also goes to the app as an
 * official message (GEL-191); left out, it goes only by mail. */
export type MeasureInput = {
  reason: string;
  until: string | null;
  message?: true;
};

export type ServerQuery = {
  q?: string;
  filter?: ServerFilter;
  /** The servers of one account, for deleting it. */
  owner?: string;
  offset?: number;
};

/** A member who could take a server over, for the operator's picker. */
export type TransferCandidate = Person & {
  email: string;
  avatar_url: string | null;
};

export type TransferServerInput = { user_id: string; note: string };

/** What becomes of one server of an account an operator deletes. */
export type ServerChoice =
  | { id: string; action: "transfer"; to: string }
  | { id: string; action: "delete" };

export type DeleteAccountInput = {
  /** The account's address, typed as a confirmation. */
  email: string;
  note: string;
  /** One choice per server the account owns. */
  servers: ServerChoice[];
};

// ---------------------------------------------------------------------------
// Meldungen

export type ReportReason =
  "spam" | "harassment" | "sexual" | "illegal" | "other";
export type ReportStatus = "open" | "dismissed" | "actioned";
export type ReportListStatus = "open" | "closed";

/** A reported server as it is now (kind `server` only). */
export type ReportedServer = {
  id: string;
  name: string;
  icon_url: string | null;
  blocked: boolean;
  directory: DirectoryState;
  /** The operator reading the report is a member of the server. */
  member: boolean;
};

type ReportFields = {
  id: string;
  /** The server, message or account id; the target may be gone since. */
  target_id: string;
  /** `null` once the reporting account is gone. */
  reporter: Person | null;
  reason: ReportReason;
  details: string;
  status: ReportStatus;
  created_at: string;
  resolved_at: string | null;
  resolved_by: Person | null;
  resolution_note: string | null;
};

/** A report on a server, a message or a person (GEL-131). */
export type Report = ServerReport | MessageReport | AccountReport;

export type ServerReport = ReportFields & {
  kind: "server";
  server: ReportedServer;
  /**
   * The directory listing as the reporter saw it when filing; `null` when
   * the report is from before v0.30 and did not come from a listing.
   */
  snapshot: ServerReportSnapshot | null;
};

export type MessageReport = ReportFields & {
  kind: "message";
  server: null;
  snapshot: MessageReportSnapshot;
};

export type AccountReport = ReportFields & {
  kind: "account";
  server: null;
  snapshot: AccountReportSnapshot;
};

/** What a server showed when it was reported (`reports.snapshot`). */
export type ServerReportSnapshot = {
  name: string;
  icon_url: string | null;
  /** The uploaded file's address, which a new banner ends (GEL-130);
   * absent in reports from before v0.30. */
  banner_url?: string | null;
  description: string;
  /** An ISO 639-1 code from the directory's list. This and the rest come
   * from the directory: absent when the reporter saw no listing. */
  language?: string;
  /** GEL-168; as the tag. */
  topic?: string;
  join_mode?: "open" | "request";
  /** The server tag (GEL-98); reports from before it have none. */
  tag?: string | null;
  tag_emoji?: string | null;
  /** The question to who wants to join (GEL-150); as the tag. */
  request_prompt?: string | null;
};

/** A message as it was when reported, kept after an edit or deletion. */
export type MessageReportSnapshot = {
  message_id: string;
  author: { id: string; name: string; avatar_url: string | null };
  content: string;
  /** File names, in order. */
  attachments: string[];
  created_at: string;
  edited_at: string | null;
  /** `null` in a DM. */
  server: { id: string; name: string } | null;
  /** `name` is `null` in a DM. Of a post (GEL-272) it is the title, empty
   * without one, and `forum_name` its forum's; reports from before v0.33
   * lack that. */
  channel: { id: string; name: string | null; forum_name?: string };
};

/** A profile card as it was when reported. */
export type AccountReportSnapshot = {
  id: string;
  name: string;
  avatar_url: string | null;
  bio: string | null;
  pronouns: string | null;
  status_text: string | null;
  /** Absent in reports from before v0.29. */
  status_emoji?: string | null;
  /** What they showed in the server they were reported from (GEL-94),
   * where that was anything. */
  server_profile?: ServerProfile & { server: { id: string; name: string } };
};

export type ReportPage = Page & { reports: Report[] };

export type ReportQuery = {
  status?: ReportListStatus;
  /** Only the reports on this server. */
  server?: string;
  offset?: number;
};

export type ResolveReportInput = {
  status: "dismissed" | "actioned";
  note?: string;
};

// ---------------------------------------------------------------------------
// Beta-Einladungen

export type InvitationStatus = "open" | "used" | "expired" | "revoked";
export type InvitationFilter = "open" | "used" | "all";

export type Invitation = {
  id: string;
  code: string;
  /** `<public URL>/register?invitation=<code>`. */
  link: string;
  email: string | null;
  note: string | null;
  created_by: Person | null;
  created_at: string;
  expires_at: string | null;
  status: InvitationStatus;
  used_by: Person | null;
  used_at: string | null;
};

export type InvitationPage = Page & { invitations: Invitation[] };

export type InvitationQuery = {
  status?: InvitationFilter;
  offset?: number;
};

export type CreateInvitationInput = {
  email?: string;
  note?: string;
  /** `null`: never expires. */
  expires_in_days: 1 | 7 | 30 | null;
  send_mail?: boolean;
};

// ---------------------------------------------------------------------------
// Auslastung

export type Usage = {
  generated_at: string;
  registration: RegistrationMode;
  accounts: {
    total: number;
    pending: number;
    disabled: number;
    new_7d: number;
    new_30d: number;
    with_live_session: number;
  };
  servers: { total: number; blocked: number; delisted: number };
  messages: { server_24h: number; server_7d: number; dm_7d: number };
  storage: {
    attachment_bytes: number;
    attachment_count: number;
    uploaded_today_bytes: number;
  };
  now: {
    /** Sockets of this API process only. */
    sockets_this_process: number;
    in_voice: number;
    live: number;
  };
};

// ---------------------------------------------------------------------------
// Feedback

export type FeedbackListStatus = "open" | "done";

/** Who sent an entry: an account, a visitor of the public form, or an
 * account that is gone. */
export type FeedbackSender =
  | {
      type: "account";
      id: string;
      name: string;
      email: string;
      avatar_url: string | null;
    }
  | { type: "visitor"; email: string; locale: "de" | "en" }
  | { type: "deleted" };

/** How an operator reply to a visitor went out by mail. */
export type FeedbackMailState = "pending" | "sent" | "failed";

export type OperatorFeedbackMessage = {
  id: string;
  from: "person" | "operator";
  /** `null` once that account is gone. */
  author: Person | null;
  text: string;
  created_at: string;
  /** Set on operator replies to a visitor, else `null`. */
  mail: FeedbackMailState | null;
};

export type OperatorFeedback = {
  id: string;
  kind: FeedbackKind;
  status: FeedbackListStatus;
  created_at: string;
  last_activity_at: string;
  done_at: string | null;
  done_by: Person | null;
  sender: FeedbackSender;
  text: string;
  image: { url: string; content_type: string; size: number } | null;
  /** The sender's call diagnostics, a JSON file (GEL-190). */
  diagnostics: { url: string; size: number } | null;
  context: EntryContext;
  /** The server and channel `context.page` names, while they exist. */
  place: Place | null;
  /** The last word is the sender's: nobody has answered it yet. */
  awaiting_reply: boolean;
  messages: OperatorFeedbackMessage[];
};

/** Where in the app an entry was sent from: a server, and a channel of it
 * unless the page was the server's own. */
export type Place = {
  server: { id: string; name: string };
  channel: { id: string; name: string } | null;
};

export type OperatorFeedbackPage = Page & { entries: OperatorFeedback[] };

export type FeedbackQuery = {
  status?: FeedbackListStatus;
  kind?: FeedbackKind;
  offset?: number;
};

// ---------------------------------------------------------------------------
// Hinweis (GEL-308)

/** `PUT /api/operator/notice`. Times are RFC 3339 in UTC; `null`: none. */
export type NoticeInput = {
  kind: NoticeKind;
  text_de: string;
  text_en: string;
  starts_at: string | null;
  ends_at: string | null;
};
