// "Meldungen": reported servers, messages and people, the open ones oldest
// first. A report is closed without action here; a server's also by taking
// it out of the directory or blocking it, which closes all of the server's
// open reports. A report filed from the directory shows the listing as it
// was then; a message's or a person's always shows what the reporter saw
// (GEL-131), as the message may be edited or gone by now.

import { useNavigate } from "@tanstack/react-router";
import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { Avatar } from "../../components/Avatar.tsx";
import { CloseIcon } from "../../components/Icons.tsx";
import { LoadError } from "../../components/LoadError.tsx";
import { Badge } from "../../components/ui/Badge.tsx";
import { ChipGroup } from "../../components/ui/ChipGroup.tsx";
import { IconButton } from "../../components/ui/IconButton.tsx";
import { SkeletonRows } from "../../components/ui/Skeleton.tsx";
import { topicName } from "../../discover/topics.ts";
import { postName } from "../../forums/postName.ts";
import { useT } from "../../i18n/catalog.ts";
import { operator } from "../../i18n/catalogs/operator.ts";
import { formatDate, formatFromNow } from "../../i18n/format.ts";
import { OperatorPageFrame } from "../OperatorPageFrame.tsx";
import { PreferenceSwitch } from "../PreferenceSwitch.tsx";
import {
  conversationPath,
  formatLanguage,
  reportedServerPath,
} from "../format.ts";
import { usePaging } from "../paging.ts";
import { statusLine } from "../../profile/status.ts";
import { AppLink, Pager, RowMenuButton, ServerName } from "../parts.tsx";
import { useOperatorOverview, useOperatorReports } from "../queries.ts";
import {
  dismissRequest,
  reportMenuEntries,
  useServerActions,
  type ReportHandlers,
} from "../serverActions.tsx";
import type {
  AccountReportSnapshot,
  ServerReportSnapshot,
  MessageReportSnapshot,
  Report,
  ReportListStatus,
  ServerReport,
} from "../types.ts";

const REPORT_FILTERS = [
  "open",
  "closed",
] as const satisfies readonly ReportListStatus[];

/** `server`: only that server's reports (`?server=`, from Server). */
export function ReportsPage({ server }: { server?: string }) {
  const t = useT(operator);
  const navigate = useNavigate();
  const [status, setStatus] = useState<ReportListStatus>("open");
  const [offset, setOffset, settle] = usePaging(status);
  const query = useOperatorReports({
    status,
    server,
    offset: offset || undefined,
  });
  const actions = useServerActions();
  const data = query.data;
  settle(
    data && !query.isPlaceholderData
      ? { rows: data.reports.length, total: data.total }
      : undefined,
  );
  // The filter names the server once a report of it was seen, and keeps the
  // name on a tab without any.
  const [serverName, setServerName] = useState<string>();
  const seen = data?.reports.find(
    (report): report is ServerReport =>
      report.kind === "server" && report.server.id === server,
  )?.server.name;
  if (seen !== undefined && seen !== serverName) setServerName(seen);

  const handlers = (report: Report): ReportHandlers => {
    const dismiss = () =>
      actions.ask(
        dismissRequest(
          { id: report.id, name: targetName(report) },
          actions.refresh,
        ),
      );
    switch (report.kind) {
      case "server": {
        const server = actions.handlers({
          id: report.server.id,
          name: report.server.name,
          directory: report.server.directory,
          blocked: report.server.blocked,
        });
        const path = reportedServerPath(report.server);
        return {
          open: () =>
            void navigate({
              to: "/operator/$page",
              params: { page: "servers" },
              search: { q: report.server.name },
            }),
          openServer: path ? () => void navigate({ href: path }) : undefined,
          dismiss,
          delist: server.delist,
          block: server.block,
        };
      }
      case "message":
        return {
          open: () =>
            void navigate({ href: conversationPath(report.snapshot) }),
          dismiss,
        };
      case "account":
        return {
          open: () =>
            void navigate({
              to: "/operator/$page",
              params: { page: "accounts" },
              search: { q: report.snapshot.name },
            }),
          dismiss,
        };
    }
  };

  return (
    <OperatorPageFrame page="reports">
      <ReportMailSwitch />
      <div className="operator-toolbar">
        <ChipGroup
          label={t("reports.filterLabel")}
          options={REPORT_FILTERS.map((value) => ({
            value,
            label: t(`reports.filter.${value}`),
          }))}
          value={status}
          onChange={setStatus}
        />
        {server ? (
          <ServerFilter
            name={serverName}
            onClear={() =>
              void navigate({
                to: "/operator/$page",
                params: { page: "reports" },
              })
            }
          />
        ) : null}
      </div>
      {query.isError && !data ? (
        <LoadError
          message={t("reports.loadFailed")}
          pending={query.isFetching}
          onRetry={() => void query.refetch()}
        />
      ) : !data ? (
        <SkeletonRows count={4} />
      ) : data.reports.length === 0 ? (
        <p className="operator-empty">{t(`reports.empty.${status}`)}</p>
      ) : (
        <>
          <ReportTable
            reports={data.reports}
            menu={(report) => reportMenuEntries(report, handlers(report))}
          />
          <Pager offset={offset} total={data.total} onOffset={setOffset} />
        </>
      )}
      {actions.dialog}
    </OperatorPageFrame>
  );
}

/** "Server: Filmclub ×": the list shows one server's reports. */
function ServerFilter({
  name,
  onClear,
}: {
  name: string | undefined;
  onClear: () => void;
}) {
  const t = useT(operator);
  const label = name
    ? t("reports.serverFilter.named", { name })
    : t("reports.serverFilter.unnamed");
  return (
    <span className="operator-filter">
      {label}
      <IconButton
        size="xs"
        label={t("reports.serverFilter.clear", { filter: label })}
        icon={<CloseIcon size={14} />}
        onClick={onClear}
      />
    </span>
  );
}

/**
 * "Mich per Mail über neue Meldungen informieren": only where the instance
 * sends mail.
 */
function ReportMailSwitch() {
  const t = useT(operator);
  if (!useOperatorOverview().data?.mail) return null;
  return (
    <PreferenceSwitch
      preference="report_mail"
      label={t("reports.mail.label")}
      description={t("reports.mail.description")}
    />
  );
}

export function ReportTable({
  reports,
  menu,
}: {
  reports: Report[];
  menu: (report: Report) => ReturnType<typeof reportMenuEntries>;
}) {
  const t = useT(operator);
  const column = {
    reason: t("reports.column.reason"),
    details: t("reports.column.details"),
    reporter: t("reports.column.reporter"),
    when: t("reports.column.when"),
  };
  return (
    <table className="operator-table operator-table--reports">
      <thead>
        <tr>
          <th scope="col">{t("reports.column.target")}</th>
          <th scope="col">{column.reason}</th>
          <th scope="col">{column.details}</th>
          <th scope="col">{column.reporter}</th>
          <th scope="col">{column.when}</th>
          <th scope="col" className="is-menu">
            <span className="sr-only">{t("reports.column.actions")}</span>
          </th>
        </tr>
      </thead>
      <tbody>
        {reports.map((report) => (
          <tr key={report.id}>
            <th scope="row" className="is-title">
              <ReportTarget report={report} />
            </th>
            <td data-label={column.reason}>
              {t(`reports.reason.${report.reason}`)}
            </td>
            <td data-label={column.details} className="is-details">
              <Details text={report.details} />
              <TargetSnapshot report={report} />
            </td>
            <td data-label={column.reporter}>
              {report.reporter?.name ?? (
                <span className="operator-muted">
                  {t("reports.reporterGone")}
                </span>
              )}
            </td>
            <td data-label={column.when}>
              <time
                dateTime={report.created_at}
                title={formatDate(report.created_at, {
                  dateStyle: "medium",
                  timeStyle: "short",
                })}
              >
                {formatFromNow(report.created_at)}
              </time>
              {report.status === "open" ? null : (
                <Resolution report={report} outcome={report.status} />
              )}
            </td>
            <td className="is-menu">
              <RowMenuButton
                label={t("reports.menuLabel", { name: targetName(report) })}
                entries={menu(report)}
              />
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

/** What a report is about, by name: the server, or the person. */
function targetName(report: Report): string {
  switch (report.kind) {
    case "server":
      return report.server.name;
    case "message":
      return report.snapshot.author.name;
    case "account":
      return report.snapshot.name;
  }
}

/** The row's title: the server, or the person and where they were. */
function ReportTarget({ report }: { report: Report }) {
  const t = useT(operator);
  switch (report.kind) {
    case "server":
      return (
        <ServerName
          server={report.server}
          badge={
            report.server.blocked ? (
              <Badge tone="danger">{t("servers.blocked")}</Badge>
            ) : null
          }
        />
      );
    case "message": {
      const { author, server, channel } = report.snapshot;
      return (
        <>
          <Person
            id={author.id}
            name={author.name}
            avatarUrl={author.avatar_url}
          />
          <span className="operator-report-place operator-muted">
            {!server
              ? t("reports.place.dm")
              : channel.forum_name === undefined
                ? t("reports.place.channel", {
                    server: server.name,
                    channel: channel.name ?? "",
                  })
                : t("reports.place.post", {
                    server: server.name,
                    post: postName(channel.forum_name, channel.name ?? ""),
                  })}
          </span>
        </>
      );
    }
    case "account":
      return (
        <>
          <Person
            id={report.snapshot.id}
            name={report.snapshot.name}
            avatarUrl={report.snapshot.avatar_url}
          />
          <span className="operator-report-place operator-muted">
            {t("reports.place.account")}
          </span>
        </>
      );
  }
}

function Person({
  id,
  name,
  avatarUrl,
}: {
  id: string;
  name: string;
  avatarUrl: string | null;
}) {
  return (
    <span className="operator-person">
      <Avatar id={id} name={name} url={avatarUrl} decorative />
      <span className="operator-server-name">{name}</span>
    </span>
  );
}

/**
 * What was reported as the reporter saw it: a message or a profile always,
 * a server's listing on request when the report came from the directory.
 */
function TargetSnapshot({ report }: { report: Report }) {
  switch (report.kind) {
    case "server":
      return report.snapshot ? (
        <SnapshotToggle
          snapshot={report.snapshot}
          reportedAt={report.created_at}
        />
      ) : null;
    case "message":
      return (
        <MessageSnapshot
          snapshot={report.snapshot}
          reportedAt={report.created_at}
        />
      );
    case "account":
      return (
        <AccountSnapshot
          snapshot={report.snapshot}
          reportedAt={report.created_at}
        />
      );
  }
}

const atMinute = (iso: string) =>
  formatDate(iso, { dateStyle: "medium", timeStyle: "short" });

/** "–", read out as "keine Angabe". */
function None() {
  const t = useT(operator);
  return (
    <>
      <span aria-hidden="true">{t("cell.none")}</span>
      <span className="sr-only">{t("cell.noneLabel")}</span>
    </>
  );
}

/**
 * The message when it was reported: when it was sent, its text and the
 * names of its files, and the way to its conversation.
 */
export function MessageSnapshot({
  snapshot,
  reportedAt,
}: {
  snapshot: MessageReportSnapshot;
  reportedAt: string;
}) {
  const t = useT(operator);
  return (
    <div className="operator-snapshot">
      <p className="operator-snapshot-title">
        {t("reports.messageSnapshot.title", { when: atMinute(reportedAt) })}
      </p>
      <dl>
        <div>
          <dt>{t("reports.messageSnapshot.sent")}</dt>
          <dd>
            <time dateTime={snapshot.created_at}>
              {atMinute(snapshot.created_at)}
            </time>
            {snapshot.edited_at ? (
              <>
                {" "}
                <span
                  className="operator-muted"
                  title={atMinute(snapshot.edited_at)}
                >
                  ({t("reports.messageSnapshot.edited")})
                </span>
              </>
            ) : null}
          </dd>
        </div>
        <div>
          <dt>{t("reports.messageSnapshot.text")}</dt>
          <dd>
            <Details text={snapshot.content} />
          </dd>
        </div>
        {snapshot.attachments.length > 0 ? (
          <div>
            <dt>{t("reports.messageSnapshot.attachments")}</dt>
            <dd>{snapshot.attachments.join(", ")}</dd>
          </div>
        ) : null}
      </dl>
      <AppLink
        className="operator-more operator-snapshot-toggle"
        href={conversationPath(snapshot)}
      >
        {t("reports.menu.open.message")}
      </AppLink>
    </div>
  );
}

/** The profile when it was reported; its name and picture head the row. */
export function AccountSnapshot({
  snapshot,
  reportedAt,
}: {
  snapshot: AccountReportSnapshot;
  reportedAt: string;
}) {
  const t = useT(operator);
  const rows = [
    ["reports.accountSnapshot.pronouns", snapshot.pronouns],
    ["reports.accountSnapshot.status", statusLine(snapshot)],
  ] as const;
  return (
    <div className="operator-snapshot">
      <p className="operator-snapshot-title">
        {t("reports.accountSnapshot.title", { when: atMinute(reportedAt) })}
      </p>
      <dl>
        {rows.map(([label, value]) => (
          <div key={label}>
            <dt>{t(label)}</dt>
            <dd>{value?.trim() ? value : <None />}</dd>
          </div>
        ))}
        <div>
          <dt>{t("reports.accountSnapshot.bio")}</dt>
          <dd>
            <Details text={snapshot.bio ?? ""} />
          </dd>
        </div>
      </dl>
      {snapshot.server_profile ? (
        <ServerProfileSnapshot
          id={snapshot.id}
          name={snapshot.name}
          profile={snapshot.server_profile}
        />
      ) : null}
    </div>
  );
}

/** What the person showed in the server they were reported from, by the
 * fields they had set there (GEL-94). */
function ServerProfileSnapshot({
  id,
  name,
  profile,
}: {
  id: string;
  name: string;
  profile: NonNullable<AccountReportSnapshot["server_profile"]>;
}) {
  const t = useT(operator);
  const { nickname, avatar_url, banner_url, bio, pronouns } = profile;
  const rows: [string, ReactNode][] = [];
  if (nickname) rows.push([t("reports.serverProfile.nickname"), nickname]);
  if (avatar_url)
    rows.push([
      t("reports.serverProfile.avatar"),
      <Avatar key="avatar" id={id} name={name} url={avatar_url} size="lg" />,
    ]);
  if (banner_url)
    rows.push([
      t("reports.serverProfile.banner"),
      t("reports.serverProfile.set"),
    ]);
  if (pronouns) rows.push([t("reports.accountSnapshot.pronouns"), pronouns]);
  if (bio)
    rows.push([
      t("reports.accountSnapshot.bio"),
      <Details key="bio" text={bio} />,
    ]);
  return (
    <>
      <p className="operator-snapshot-title">
        {t("reports.serverProfile.title", { server: profile.server.name })}
      </p>
      <dl>
        {rows.map(([label, value]) => (
          <div key={label}>
            <dt>{label}</dt>
            <dd>{value}</dd>
          </div>
        ))}
      </dl>
    </>
  );
}

/** How a closed report was closed: outcome, by whom, when, and the note. */
function Resolution({
  report,
  outcome,
}: {
  report: Report;
  outcome: "dismissed" | "actioned";
}) {
  const t = useT(operator);
  return (
    <div className="operator-resolution">
      <Badge tone={outcome === "actioned" ? "warning" : "neutral"}>
        {t(`reports.outcome.${outcome}`)}
      </Badge>
      <span className="operator-muted">
        {" "}
        {report.resolved_by?.name ?? t("reports.resolverGone")}
        {report.resolved_at ? (
          <>
            {" · "}
            <time
              dateTime={report.resolved_at}
              title={formatDate(report.resolved_at, {
                dateStyle: "medium",
                timeStyle: "short",
              })}
            >
              {formatFromNow(report.resolved_at)}
            </time>
          </>
        ) : null}
      </span>
      {report.resolution_note ? (
        <p className="operator-muted">{report.resolution_note}</p>
      ) : null}
    </div>
  );
}

/** Two lines, and the rest behind "Mehr anzeigen" when there is more. */
function Details({ text }: { text: string }) {
  const t = useT(operator);
  const box = useRef<HTMLParagraphElement>(null);
  const [open, setOpen] = useState(false);
  const [overflows, setOverflows] = useState(false);
  useLayoutEffect(() => {
    const element = box.current;
    if (element && !open)
      setOverflows(element.scrollHeight > element.clientHeight + 1);
  }, [text, open]);
  if (!text.trim()) return <None />;
  return (
    <>
      <p ref={box} className={`operator-details${open ? " is-open" : ""}`}>
        {text}
      </p>
      {overflows || open ? (
        <button
          type="button"
          className="operator-more"
          aria-expanded={open}
          onClick={() => setOpen((value) => !value)}
        >
          {open ? t("reports.less") : t("reports.more")}
        </button>
      ) : null}
    </>
  );
}

/** "Eintrag im Verzeichnis anzeigen", or "Angaben des Servers anzeigen"
 * where the reporter saw no listing, and the copy below it when open. */
function SnapshotToggle({
  snapshot,
  reportedAt,
}: {
  snapshot: ServerReportSnapshot;
  reportedAt: string;
}) {
  const t = useT(operator);
  const id = useId();
  const [open, setOpen] = useState(false);
  return (
    <>
      <button
        type="button"
        className="operator-more operator-snapshot-toggle"
        aria-expanded={open}
        aria-controls={open ? id : undefined}
        onClick={() => setOpen((value) => !value)}
      >
        {snapshot.language
          ? t(open ? "reports.snapshot.hide" : "reports.snapshot.show")
          : t(
              open
                ? "reports.serverSnapshot.hide"
                : "reports.serverSnapshot.show",
            )}
      </button>
      {open ? (
        <ServerSnapshot id={id} snapshot={snapshot} reportedAt={reportedAt} />
      ) : null}
    </>
  );
}

/**
 * The server as the reporter saw it: name, description and banner, and from
 * its listing the language, topic, join mode and server tag, headed by when that
 * was, so it does not read as the current one.
 */
export function ServerSnapshot({
  id,
  snapshot,
  reportedAt,
}: {
  id?: string;
  snapshot: ServerReportSnapshot;
  reportedAt: string;
}) {
  const t = useT(operator);
  return (
    <div id={id} className="operator-snapshot">
      <p className="operator-snapshot-title">
        {t(
          snapshot.language
            ? "reports.snapshot.title"
            : "reports.serverSnapshot.title",
          { when: atMinute(reportedAt) },
        )}
      </p>
      <dl>
        <div>
          <dt>{t("reports.snapshot.name")}</dt>
          <dd>{snapshot.name}</dd>
        </div>
        <div>
          <dt>{t("reports.snapshot.description")}</dt>
          <dd className="operator-snapshot-text">
            {snapshot.description.trim() ? snapshot.description : <None />}
          </dd>
        </div>
        {snapshot.banner_url ? (
          <div>
            <dt>{t("reports.snapshot.banner")}</dt>
            <dd>
              <a
                className="operator-snapshot-text"
                href={snapshot.banner_url}
                target="_blank"
                rel="noreferrer"
              >
                {snapshot.banner_url}
              </a>
            </dd>
          </div>
        ) : null}
        {snapshot.language ? (
          <div>
            <dt>{t("reports.snapshot.language")}</dt>
            <dd>{formatLanguage(snapshot.language)}</dd>
          </div>
        ) : null}
        {snapshot.topic ? (
          <div>
            <dt>{t("reports.snapshot.topic")}</dt>
            <dd>{topicName(snapshot.topic)}</dd>
          </div>
        ) : null}
        {snapshot.join_mode ? (
          <div>
            <dt>{t("reports.snapshot.joinMode")}</dt>
            <dd>{t(`reports.snapshot.join.${snapshot.join_mode}`)}</dd>
          </div>
        ) : null}
        {snapshot.request_prompt ? (
          <div>
            <dt>{t("reports.snapshot.requestPrompt")}</dt>
            <dd>{snapshot.request_prompt}</dd>
          </div>
        ) : null}
        {snapshot.tag ? (
          <div>
            <dt>{t("reports.snapshot.tag")}</dt>
            <dd>
              {[snapshot.tag_emoji, snapshot.tag].filter(Boolean).join(" ")}
            </dd>
          </div>
        ) : null}
      </dl>
    </div>
  );
}
