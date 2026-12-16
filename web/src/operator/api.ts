// One function per `/api/operator/*` route. No caching here; `queries.ts`
// owns that. Everyone but an operator gets `404 not_found` from these.

import { api } from "../api/client.ts";
import type { Notice } from "../notice/notice.ts";
import type {
  Account,
  AccountPage,
  AccountQuery,
  CreateInvitationInput,
  DeleteAccountInput,
  FeedbackQuery,
  Invitation,
  InvitationPage,
  InvitationQuery,
  MeasureInput,
  NoticeInput,
  OperatorFeedback,
  OperatorFeedbackMessage,
  OperatorFeedbackPage,
  OperatorMessageSent,
  OperatorOverview,
  OperatorPreferences,
  Place,
  Report,
  ReportedServer,
  ReportPage,
  ReportQuery,
  ResolveReportInput,
  ServerAdmin,
  ServerReport,
  ServerAdminPage,
  ServerQuery,
  TransferCandidate,
  TransferServerInput,
  Usage,
} from "./types.ts";

/** `?a=1&b=x` from the set values, or nothing when none is set. */
export function searchOf(
  params: Record<string, string | number | undefined>,
): string {
  const search = new URLSearchParams();
  for (const [name, value] of Object.entries(params)) {
    if (value === undefined || value === "") continue;
    search.set(name, String(value));
  }
  const text = search.toString();
  return text ? `?${text}` : "";
}

/** What a v0.19 server leaves out of the overview (remove in v0.21). */
type WireOverview = Omit<OperatorOverview, "report_mail" | "warnings"> &
  Partial<Pick<OperatorOverview, "report_mail" | "warnings">>;

export const getOverview = async (
  signal?: AbortSignal,
): Promise<OperatorOverview> => {
  const overview = await api<WireOverview>("/operator", { signal });
  return {
    ...overview,
    report_mail: overview.report_mail ?? null,
    warnings: overview.warnings ?? [],
  };
};

/** Whether this operator gets a mail per new report. */
export const updatePreferences = (input: OperatorPreferences) =>
  api<OperatorPreferences>("/operator/preferences", {
    method: "PATCH",
    body: input,
  });

export const listAccounts = (query: AccountQuery, signal?: AbortSignal) =>
  api<AccountPage>(`/operator/accounts${searchOf(query)}`, { signal });

export const disableAccount = (id: string, input: MeasureInput) =>
  api<Account>(`/operator/accounts/${id}/disable`, {
    method: "POST",
    body: input,
  });

export const enableAccount = (id: string) =>
  api<Account>(`/operator/accounts/${id}/enable`, { method: "POST" });

/** Mails a new confirmation link; `429` past the address's hourly mails. */
export const resendConfirmation = (id: string) =>
  api<Account>(`/operator/accounts/${id}/resend-confirmation`, {
    method: "POST",
  });

/** Sends the account an official message (GEL-191); `422 {"content": …}`
 * for an empty or too long one. */
export const sendOfficialMessage = (id: string, content: string) =>
  api<OperatorMessageSent>(`/operator/accounts/${id}/messages`, {
    method: "POST",
    body: { content },
  });

/** The official messages sent to the account, newest first, 100 at most. */
export const listOfficialMessages = (id: string, signal?: AbortSignal) =>
  api<{ messages: OperatorMessageSent[] }>(
    `/operator/accounts/${id}/messages`,
    { signal },
  );

/** Marks the address confirmed, after checking with its owner. */
export const confirmAccount = (id: string) =>
  api<Account>(`/operator/accounts/${id}/confirm`, { method: "POST" });

/** Deletes the account as its owner would, after handing over or deleting
 * each of its servers; `409 owns_servers` when `servers` misses one. */
export const deleteAccount = (id: string, input: DeleteAccountInput) =>
  api<null>(`/operator/accounts/${id}/delete`, { method: "POST", body: input });

export const listServerAdmins = (query: ServerQuery, signal?: AbortSignal) =>
  api<ServerAdminPage>(`/operator/servers${searchOf(query)}`, { signal });

export const delistServer = (id: string, input: MeasureInput) =>
  api<ServerAdmin>(`/operator/servers/${id}/delist`, {
    method: "POST",
    body: input,
  });

export const relistServer = (id: string) =>
  api<ServerAdmin>(`/operator/servers/${id}/relist`, { method: "POST" });

export const blockServer = (id: string, input: MeasureInput) =>
  api<ServerAdmin>(`/operator/servers/${id}/block`, {
    method: "POST",
    body: input,
  });

export const unblockServer = (id: string) =>
  api<ServerAdmin>(`/operator/servers/${id}/unblock`, { method: "POST" });

/** The member becomes the owner; the former owner stays a member. */
export const transferServer = (id: string, input: TransferServerInput) =>
  api<ServerAdmin>(`/operator/servers/${id}/transfer`, {
    method: "POST",
    body: input,
  });

/** The members who could own the server, by name, 50 at most. */
export const listTransferCandidates = (
  id: string,
  q: string | undefined,
  signal?: AbortSignal,
) =>
  api<{ members: TransferCandidate[] }>(
    `/operator/servers/${id}/members${searchOf({ q })}`,
    { signal },
  );

/** A reported server as a v0.19 server sends it, without `member`. */
type WireReportedServer = Omit<ReportedServer, "member"> & {
  member?: boolean;
};

/** A report as a v0.19 server sends it: always a server's, without `kind`
 *  and `target_id` (remove in v0.21). */
type WireReport =
  | Exclude<Report, ServerReport>
  | (Omit<ServerReport, "server"> & { server: WireReportedServer })
  | (Omit<ServerReport, "kind" | "target_id" | "server"> & {
      kind?: undefined;
      target_id?: undefined;
      server: WireReportedServer;
    });

const fromWire = (report: WireReport): Report => {
  if (report.kind === "message" || report.kind === "account") return report;
  const server = { ...report.server, member: report.server.member ?? false };
  return {
    ...report,
    kind: "server",
    target_id: report.target_id ?? server.id,
    server,
  };
};

export const listReports = async (query: ReportQuery, signal?: AbortSignal) => {
  const page = await api<
    Omit<ReportPage, "reports"> & { reports: WireReport[] }
  >(`/operator/reports${searchOf(query)}`, { signal });
  return { ...page, reports: page.reports.map(fromWire) };
};

export const resolveReport = async (id: string, input: ResolveReportInput) =>
  fromWire(
    await api<WireReport>(`/operator/reports/${id}/resolve`, {
      method: "POST",
      body: input,
    }),
  );

export const listInvitations = (query: InvitationQuery, signal?: AbortSignal) =>
  api<InvitationPage>(`/operator/invitations${searchOf(query)}`, { signal });

export const createInvitation = (input: CreateInvitationInput) =>
  api<Invitation>("/operator/invitations", { method: "POST", body: input });

export const revokeInvitation = (id: string) =>
  api<null>(`/operator/invitations/${id}`, { method: "DELETE" });

export const getUsage = (signal?: AbortSignal) =>
  api<Usage>("/operator/usage", { signal });

/** An entry as a v0.19 server sends it, without `place` (remove in
 *  v0.21). */
type WireFeedback = Omit<OperatorFeedback, "place"> & {
  place?: Place | null;
};

const feedbackFromWire = (entry: WireFeedback): OperatorFeedback => ({
  ...entry,
  place: entry.place ?? null,
});

export const listFeedback = async (
  query: FeedbackQuery,
  signal?: AbortSignal,
) => {
  const page = await api<
    Omit<OperatorFeedbackPage, "entries"> & { entries: WireFeedback[] }
  >(`/operator/feedback${searchOf(query)}`, { signal });
  return { ...page, entries: page.entries.map(feedbackFromWire) };
};

export const getFeedback = async (id: string, signal?: AbortSignal) =>
  feedbackFromWire(
    await api<WireFeedback>(`/operator/feedback/${id}`, { signal }),
  );

/** A reply to a visitor goes out by mail; to an account, it waits in
 * Einstellungen → Feedback. */
export const replyFeedback = (id: string, text: string) =>
  api<OperatorFeedbackMessage>(`/operator/feedback/${id}/messages`, {
    method: "POST",
    body: { text },
  });

export const markFeedbackDone = (id: string) =>
  api<OperatorFeedback>(`/operator/feedback/${id}/done`, { method: "POST" });

export const reopenFeedback = (id: string) =>
  api<OperatorFeedback>(`/operator/feedback/${id}/reopen`, { method: "POST" });

export const deleteFeedback = (id: string) =>
  api<null>(`/operator/feedback/${id}`, { method: "DELETE" });

/** Replaces the active notice with a new one (new id); 422 names the field. */
export const publishNotice = (input: NoticeInput) =>
  api<Notice>("/operator/notice", { method: "PUT", body: input });

/** Removes the active notice; `204` also when there was none. */
export const removeNotice = () =>
  api<null>("/operator/notice", { method: "DELETE" });
