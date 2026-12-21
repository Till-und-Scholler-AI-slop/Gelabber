// Audit-Log in the server settings (GEL-140): the server's management
// actions, newest first, fifty at a time, filtered by person and kind.

import { useId, useState } from "react";

import { Avatar } from "../components/Avatar.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { formatFull, formatWhen } from "../components/messageTime.ts";
import { Button } from "../components/ui/Button.tsx";
import { FormField } from "../components/ui/FormField.tsx";
import { Select } from "../components/ui/Select.tsx";
import { useT } from "../i18n/catalog.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { compareNames } from "../i18n/format.ts";
import { AUDIT_KINDS, auditText, personName } from "../servers/auditText.ts";
import { useAuditLog } from "../servers/queries.ts";
import type {
  AuditEntry,
  AuditFilter,
  ServerDetail,
} from "../servers/types.ts";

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
        <ul className="server-settings-list">
          {entries.map((entry) => (
            <AuditRow key={entry.id} entry={entry} />
          ))}
        </ul>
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

/** Who, what, the changed fields, why, and when. */
function AuditRow({ entry }: { entry: AuditEntry }) {
  const t = useT(serverSettings);
  const { sentence, changes } = auditText(entry);
  return (
    <li className="server-settings-row server-audit-row">
      <Avatar
        id={entry.actor?.id ?? null}
        name={personName(entry.actor)}
        url={entry.actor?.avatar_url ?? null}
        decorative
      />
      <div className="server-settings-row__main">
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
        <time
          className="settings-hint"
          dateTime={entry.created_at}
          title={formatFull(entry.created_at)}
        >
          {formatWhen(entry.created_at)}
        </time>
      </div>
    </li>
  );
}
