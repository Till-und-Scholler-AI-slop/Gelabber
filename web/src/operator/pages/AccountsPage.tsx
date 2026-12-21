// "Konten": every account of the instance, newest first, with its servers
// and status, and what an operator can do to it.

import { useState } from "react";

import { Avatar } from "../../components/Avatar.tsx";
import { LoadError } from "../../components/LoadError.tsx";
import { useDebouncedValue } from "../../components/useDebouncedValue.ts";
import { Badge } from "../../components/ui/Badge.tsx";
import { ChipGroup } from "../../components/ui/ChipGroup.tsx";
import { SkeletonRows } from "../../components/ui/Skeleton.tsx";
import { useT } from "../../i18n/catalog.ts";
import { operator } from "../../i18n/catalogs/operator.ts";
import { formatDate } from "../../i18n/format.ts";
import { OperatorPageFrame } from "../OperatorPageFrame.tsx";
import { PreferenceSwitch } from "../PreferenceSwitch.tsx";
import { accountMenuEntries, useAccountActions } from "../accountActions.tsx";
import { formatCount } from "../format.ts";
import {
  Pager,
  RowMenuButton,
  SEARCH_DEBOUNCE_MS,
  SearchField,
  Until,
} from "../parts.tsx";
import { usePaging } from "../paging.ts";
import { useOperatorAccounts, useOperatorOverview } from "../queries.ts";
import type { Account, AccountFilter, AccountStatus } from "../types.ts";

// "Unbestätigt" lists pending registrations and the accounts from a time
// without account mail alike: both need their address confirmed. "Löschung
// fällig" lists the accounts the retention rule deletes, empty while it is
// off.
const ACCOUNT_FILTERS = [
  "all",
  "disabled",
  "deactivated",
  "unconfirmed",
  "due",
] as const satisfies readonly AccountFilter[];

const STATUS_TONE = {
  active: "success",
  pending: "warning",
  unconfirmed: "warning",
  disabled: "danger",
  deactivated: "neutral",
} as const satisfies Record<AccountStatus, string>;

export function AccountsPage({ q }: { q?: string }) {
  const t = useT(operator);
  const [input, setInput] = useState(q ?? "");
  const search = useDebouncedValue(input.trim(), SEARCH_DEBOUNCE_MS);
  const [filter, setFilter] = useState<AccountFilter>("all");
  const [offset, setOffset, settle] = usePaging(`${filter}\n${search}`);
  const query = useOperatorAccounts({
    q: search || undefined,
    filter,
    offset: offset || undefined,
  });
  const actions = useAccountActions();
  const mailFailing = useOperatorOverview().data?.mail_failing === true;
  const data = query.data;
  settle(
    data && !query.isPlaceholderData
      ? { rows: data.accounts.length, total: data.total }
      : undefined,
  );

  return (
    <OperatorPageFrame page="accounts">
      {mailFailing ? (
        <p className="operator-notice">{t("accounts.mailFailing")}</p>
      ) : null}
      <PreferenceSwitch
        preference="profile_badge"
        label={t("accounts.badge.label")}
        description={t("accounts.badge.description")}
      />
      <div className="operator-toolbar">
        <SearchField
          label={t("accounts.searchLabel")}
          value={input}
          onChange={setInput}
        />
        <ChipGroup
          label={t("accounts.filterLabel")}
          options={ACCOUNT_FILTERS.map((value) => ({
            value,
            label: t(`accounts.filter.${value}`),
          }))}
          value={filter}
          onChange={setFilter}
        />
      </div>
      {query.isError && !data ? (
        <LoadError
          message={t("accounts.loadFailed")}
          pending={query.isFetching}
          onRetry={() => void query.refetch()}
        />
      ) : !data ? (
        <SkeletonRows count={4} />
      ) : data.accounts.length === 0 ? (
        <p className="operator-empty">{t("accounts.empty")}</p>
      ) : (
        <>
          <AccountTable
            accounts={data.accounts}
            menu={(account) =>
              accountMenuEntries(account, actions.handlers(account))
            }
            onShowSent={actions.showSent}
          />
          <Pager offset={offset} total={data.total} onOffset={setOffset} />
        </>
      )}
      {actions.dialog}
    </OperatorPageFrame>
  );
}

export function AccountTable({
  accounts,
  menu,
  onShowSent,
}: {
  accounts: Account[];
  menu: (account: Account) => ReturnType<typeof accountMenuEntries>;
  /** Opens the official messages sent to the account (GEL-191). */
  onShowSent: (account: Account) => void;
}) {
  const t = useT(operator);
  const column = {
    email: t("accounts.column.email"),
    since: t("accounts.column.since"),
    servers: t("accounts.column.servers"),
    status: t("accounts.column.status"),
  };
  return (
    <table className="operator-table operator-table--accounts">
      <thead>
        <tr>
          <th scope="col">{t("accounts.column.name")}</th>
          <th scope="col">{column.email}</th>
          <th scope="col">{column.since}</th>
          <th
            scope="col"
            className="is-number"
            title={t("accounts.column.serversHint")}
          >
            {column.servers}
          </th>
          <th scope="col">{column.status}</th>
          <th scope="col" className="is-menu">
            <span className="sr-only">{t("accounts.column.actions")}</span>
          </th>
        </tr>
      </thead>
      <tbody>
        {accounts.map((account) => {
          const entries = menu(account);
          return (
            <tr key={account.id}>
              <th scope="row" className="is-title">
                <span className="operator-person">
                  <Avatar
                    id={account.id}
                    name={account.name}
                    url={account.avatar_url}
                    decorative
                  />
                  <span className="operator-server-name">{account.name}</span>
                  {account.operator ? (
                    <Badge tone="accent">{t("accounts.operator")}</Badge>
                  ) : null}
                </span>
              </th>
              <td data-label={column.email} className="is-email">
                {account.email}
              </td>
              <td data-label={column.since}>
                <time dateTime={account.created_at}>
                  {formatDate(account.created_at, { dateStyle: "medium" })}
                </time>
              </td>
              <td data-label={column.servers} className="is-number">
                <span aria-hidden="true">
                  {t("accounts.servers", {
                    owned: formatCount(account.owned_servers),
                    member: formatCount(account.member_servers),
                  })}
                </span>
                <span className="sr-only">
                  {t("accounts.serversLabel", {
                    owned: formatCount(account.owned_servers),
                    member: formatCount(account.member_servers),
                  })}
                </span>
              </td>
              <td data-label={column.status}>
                <Badge
                  tone={STATUS_TONE[account.status]}
                  title={
                    account.disabled_reason
                      ? t("accounts.disabledReason", {
                          reason: account.disabled_reason,
                        })
                      : account.status === "unconfirmed"
                        ? t("accounts.unconfirmedHint")
                        : undefined
                  }
                >
                  {t(`accounts.status.${account.status}`)}
                </Badge>
                {account.status === "disabled" ? (
                  <Until at={account.disabled_until} />
                ) : null}
                {account.deletion_due_on ? (
                  <div
                    className="operator-due"
                    title={t("accounts.deletionDueHint")}
                  >
                    {t("accounts.deletionDue", {
                      date: formatDate(account.deletion_due_on, {
                        dateStyle: "medium",
                        timeZone: "UTC",
                      }),
                    })}
                  </div>
                ) : null}
                {account.messages_sent ? (
                  <button
                    type="button"
                    className="operator-official-sent"
                    onClick={() => onShowSent(account)}
                  >
                    {t("accounts.officialSent", {
                      count: account.messages_sent,
                    })}
                  </button>
                ) : null}
              </td>
              <td className="is-menu">
                {entries.length > 0 ? (
                  <RowMenuButton
                    label={t("row.menuLabel", { name: account.name })}
                    entries={entries}
                  />
                ) : null}
              </td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}
