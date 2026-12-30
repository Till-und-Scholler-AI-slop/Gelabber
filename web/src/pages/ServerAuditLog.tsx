// Server settings › Verlauf (GEL-140): the server's management actions by
// day, newest first, fifty at a time, filtered by person and kind.

import { Fragment, useId, useState } from "react";

import { Avatar } from "../components/Avatar.tsx";
import { LoadError } from "../components/LoadError.tsx";
import {
  dayBreak,
  dayLabel,
  formatClock,
  formatFull,
} from "../components/messageTime.ts";
import { Button } from "../components/ui/Button.tsx";
import { FormField } from "../components/ui/FormField.tsx";
import { Select } from "../components/ui/Select.tsx";
import { useT } from "../i18n/catalog.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { compareNames } from "../i18n/format.ts";
import {
  AUDIT_KINDS,
  auditGroups,
  auditText,
  personName,
  type AuditGroup,
} from "../servers/auditText.ts";
import { useAuditLog } from "../servers/queries.ts";
import type { AuditFilter, ServerDetail } from "../servers/types.ts";

/** The filters, the entries, and "Mehr laden" while there are more. */
export function AuditLog({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const personId = useId();
  const kindId = useId();
  const [filter, setFilter] = useState<AuditFilter>({});
  const log = useAuditLog(server.id, filter);
  const entries = log.data?.pages.flatMap((page) => page.entries) ?? [];
  const people = [...server.members].sort((a, b) =>
    compareNames(a.name, b.name),
  );

  let body;
  if (log.isPending)
    body = <p className="settings-hint">{t("audit.loading")}</p>;
  else if (log.isError && !log.data)
    body = (
      <LoadError
        message={t("audit.loadFailed")}
        pending={log.isFetching}
        onRetry={() => void log.refetch()}
      />
    );
  else if (entries.length === 0)
    body = (
      <p className="settings-hint">
        {filter.actor || filter.kind
          ? t("audit.emptyFiltered")
          : t("audit.empty")}
      </p>
    );
  else
    body = (
      <>
        <div className="server-audit-log">
          {byDay(auditGroups(entries)).map((groups) => {
            const day = groups[0]!.entry.created_at;
            return (
              <Fragment key={day}>
                <h3>{dayLabel(day)}</h3>
                <ul>
                  {groups.map((group) => (
                    <AuditRow key={group.entry.id} group={group} />
                  ))}
                </ul>
              </Fragment>
            );
          })}
        </div>
        {log.isFetchNextPageError ? (
          <LoadError
            message={t("audit.moreFailed")}
            pending={log.isFetchingNextPage}
            onRetry={() => void log.fetchNextPage()}
          />
        ) : log.hasNextPage ? (
          <div className="settings-actions">
            <Button
              size="sm"
              pending={log.isFetchingNextPage}
              pendingLabel={t("audit.loadingMore")}
              onClick={() => void log.fetchNextPage()}
            >
              {t("audit.more")}
            </Button>
          </div>
        ) : null}
      </>
    );

  return (
    <>
      <div className="server-audit-filters">
        <FormField id={personId} label={t("audit.person")}>
          <Select
            id={personId}
            value={filter.actor ?? ""}
            onChange={(event) =>
              setFilter({ ...filter, actor: event.target.value || undefined })
            }
          >
            <option value="">{t("audit.all")}</option>
            {people.map((member) => (
              <option key={member.user_id} value={member.user_id}>
                {member.name}
              </option>
            ))}
          </Select>
        </FormField>
        <FormField id={kindId} label={t("audit.kind")}>
          <Select
            id={kindId}
            value={filter.kind ?? ""}
            onChange={(event) =>
              setFilter({
                ...filter,
                kind: AUDIT_KINDS.find((kind) => kind === event.target.value),
              })
            }
          >
            <option value="">{t("audit.all")}</option>
            {AUDIT_KINDS.map((kind) => (
              <option key={kind} value={kind}>
                {t(`audit.kind.${kind}`)}
              </option>
            ))}
          </Select>
        </FormField>
      </div>
      {body}
    </>
  );
}

/** The groups of each day, a list per day. */
function byDay(groups: readonly AuditGroup[]): AuditGroup[][] {
  const days: AuditGroup[][] = [];
  for (const group of groups) {
    const last = days.at(-1);
    if (last && !dayBreak(last[0]!.entry, group.entry)) last.push(group);
    else days.push([group]);
  }
  return days;
}

/** Who, what, the changed fields, why, and at what time. */
function AuditRow({ group: { entry, users } }: { group: AuditGroup }) {
  const t = useT(serverSettings);
  const { sentence, changes } = auditText(entry, users);
  return (
    <li className="server-audit-row">
      <Avatar
        id={entry.actor?.id ?? null}
        name={personName(entry.actor)}
        url={entry.actor?.avatar_url ?? null}
        size="sm"
        decorative
      />
      <div className="server-audit-row__main">
        <span className="server-audit-sentence">{sentence}</span>
        {changes.length > 0 ? (
          <ul className="server-audit-changes">
            {changes.map((line, index) => (
              <li key={`${index}:${line}`}>{line}</li>
            ))}
          </ul>
        ) : null}
        {entry.reason ? (
          <p className="server-audit-reason">
            {t("audit.reason", { reason: entry.reason })}
          </p>
        ) : null}
      </div>
      <time
        className="settings-hint"
        dateTime={entry.created_at}
        title={formatFull(entry.created_at)}
      >
        {formatClock(entry.created_at)}
      </time>
    </li>
  );
}
