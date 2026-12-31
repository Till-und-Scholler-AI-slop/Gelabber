// Server settings › Mitglieder: everyone, searched, sorted and filtered
// (GEL-166), their roles, and several of them at once (GEL-121).

import { useCallback, useId, useState } from "react";

import { useUserId } from "../auth/scope.ts";
import { FilterIcon, SearchIcon } from "../components/Icons.tsx";
import { MoreButton } from "../components/MoreButton.tsx";
import { levelName } from "../components/notificationActions.ts";
import type { MenuEntry } from "../components/rowMenuEntries.ts";
import { Button } from "../components/ui/Button.tsx";
import { FormField } from "../components/ui/FormField.tsx";
import { Input } from "../components/ui/Input.tsx";
import { Select } from "../components/ui/Select.tsx";
import { useT } from "../i18n/catalog.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { useNicknames } from "../people/nicknames.ts";
import {
  inviteCodes,
  visibleMembers,
  type MemberSort,
  type RoleFilter,
} from "../servers/memberList.ts";
import { can } from "../servers/permissions.ts";
import {
  useMemberJoins,
  useServerSafety,
  useUpdateServer,
} from "../servers/queries.ts";
import { SELECTION_MAX, maySelect } from "../servers/roles.ts";
import type { Member, ServerDetail } from "../servers/types.ts";
import { MemberSelectionBar } from "./MemberSelection.tsx";
import { PruneMembersDialog } from "./PruneMembers.tsx";
import { MemberRow, MemberRows } from "./ServerMemberRows.tsx";

const SORT_LABEL = {
  oldest: "members.sortOldest",
  newest: "members.sortNewest",
  name: "members.sortName",
} as const satisfies Record<MemberSort, string>;

/** The role select's value: "all", "none" or a role id. */
const roleFilter = (value: string): RoleFilter =>
  value === "all" || value === "none" ? value : { roleId: value };

export function ServerMembers({
  server,
  onManageRoles,
}: {
  server: ServerDetail;
  onManageRoles: () => void;
}) {
  const t = useT(serverSettings);
  const manage = can(server, "manage_server");
  const moderate = can(server, "moderate_members");
  const me = useUserId();
  // How each member joined: moderators only (GEL-166). A disabled query
  // still answers from its cache, so a role preview or a lost right must
  // not show what was loaded before.
  const { data: cachedJoins } = useMemberJoins(server.id, moderate);
  const joins = moderate ? cachedJoins : undefined;
  const [search, setSearch] = useState("");
  const [sort, setSort] = useState<MemberSort>("oldest");
  const [pickedRole, setRole] = useState("all");
  const [pickedInvite, setInvite] = useState("");
  // In a narrow window the selects wait behind one button.
  const [filtering, setFiltering] = useState(false);
  const codes = joins ? inviteCodes(server.members, joins) : [];
  // A role deleted or a code no member holds any more: everyone again.
  const role =
    pickedRole === "all" ||
    pickedRole === "none" ||
    server.roles.some((r) => r.id === pickedRole)
      ? pickedRole
      : "all";
  const invite = codes.includes(pickedInvite) ? pickedInvite : "";
  const filters = [sort !== "oldest", role !== "all", invite !== ""].filter(
    Boolean,
  ).length;
  const nicknames = useNicknames();
  const shown = visibleMembers(server.members, joins, {
    search,
    sort,
    role: roleFilter(role),
    invite: invite || null,
    nicknames,
  });
  const joinOf = new Map(joins?.map((join) => [join.user_id, join]));
  const id = useId();
  // Whose name holds one of the server's blocked words (GEL-154).
  const { data: safety } = useServerSafety(server.id, manage || moderate);
  const flagged = new Set(safety?.flagged_members);
  // Selected user ids (GEL-121). Only members still here and still
  // selectable count, so one who left or rose above the caller drops out.
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const selectable = (member: Member) => maySelect(server, me, member);
  const chosen = server.members.filter(
    (member) => selected.has(member.user_id) && selectable(member),
  );
  const toggle = useCallback(
    (userId: string) =>
      setSelected((current) => {
        const next = new Set(current);
        if (!next.delete(userId)) next.add(userId);
        return next;
      }),
    [setSelected],
  );
  const selects = server.members.some(selectable);
  return (
    <>
      <div className="server-members-tools">
        <div className="server-settings-search">
          <SearchIcon size={16} aria-hidden="true" />
          <Input
            type="search"
            aria-label={t("members.search")}
            placeholder={t("members.search")}
            value={search}
            onChange={(event) => setSearch(event.target.value)}
          />
        </div>
        <Button
          className="server-members-tools__filter"
          icon={<FilterIcon size={16} />}
          aria-expanded={filtering}
          aria-controls={`${id}-filters`}
          onClick={() => setFiltering((open) => !open)}
        >
          {filters > 0
            ? t("members.filterCount", { count: filters })
            : t("members.filter")}
        </Button>
        <MembersMore server={server} />
      </div>
      <div
        id={`${id}-filters`}
        className="server-members-filters"
        data-open={filtering || undefined}
      >
        <FormField id={`${id}-sort`} label={t("members.sort")}>
          <Select
            id={`${id}-sort`}
            value={sort}
            onChange={(event) => setSort(event.target.value as MemberSort)}
          >
            {(Object.keys(SORT_LABEL) as MemberSort[]).map((key) => (
              <option key={key} value={key}>
                {t(SORT_LABEL[key])}
              </option>
            ))}
          </Select>
        </FormField>
        <FormField id={`${id}-role`} label={t("members.filterRole")}>
          <Select
            id={`${id}-role`}
            value={role}
            onChange={(event) => setRole(event.target.value)}
          >
            <option value="all">{t("members.filterAllRoles")}</option>
            <option value="none">{t("members.filterNoRole")}</option>
            {server.roles.map((r) => (
              <option key={r.id} value={r.id}>
                {r.name}
              </option>
            ))}
          </Select>
        </FormField>
        {codes.length > 0 ? (
          <FormField id={`${id}-invite`} label={t("members.filterInvite")}>
            <Select
              id={`${id}-invite`}
              value={invite}
              onChange={(event) => setInvite(event.target.value)}
            >
              <option value="">{t("members.filterAllInvites")}</option>
              {codes.map((code) => (
                <option key={code} value={code}>
                  {code}
                </option>
              ))}
            </Select>
          </FormField>
        ) : null}
      </div>
      {selects ? (
        <MemberSelectionBar
          server={server}
          chosen={chosen}
          onClear={() => setSelected(new Set())}
        />
      ) : null}
      {shown.length === 0 ? (
        <p className="settings-hint">{t("members.noMatch")}</p>
      ) : (
        <MemberRows total={server.members.length} members={shown}>
          {(member, lazyPicture) => (
            <MemberRow
              lazyPicture={lazyPicture}
              server={server}
              member={member}
              // Without the list (no right, loading, failed): no source.
              join={
                joins && !member.bot
                  ? (joinOf.get(member.user_id) ?? null)
                  : undefined
              }
              flagged={flagged.has(member.user_id)}
              selection={
                !selects
                  ? "none"
                  : !selectable(member)
                    ? "locked"
                    : chosen.length >= SELECTION_MAX
                      ? "full"
                      : "open"
              }
              selected={chosen.includes(member)}
              onToggle={toggle}
              onManageRoles={onManageRoles}
            />
          )}
        </MemberRows>
      )}
    </>
  );
}

/** What is needed rarely: the notifications of members without a setting of
 * their own (GEL-203), which applies at once, and removing the inactive. */
function MembersMore({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const update = useUpdateServer(server.id);
  const [pruning, setPruning] = useState(false);
  const entries: MenuEntry[] = [];
  if (can(server, "manage_server"))
    entries.push({
      kind: "submenu",
      label: t("members.defaultLevel"),
      icon: "bell",
      entries: (["all", "mentions"] as const).map((level) => ({
        kind: "radio",
        label: levelName(level),
        checked: server.default_notify_level === level,
        onSelect: () => update.mutate({ default_notify_level: level }),
      })),
    });
  if (can(server, "moderate_members"))
    entries.push({
      kind: "item",
      label: t("prune.open"),
      icon: "users",
      onSelect: () => setPruning(true),
    });
  if (entries.length === 0) return null;
  return (
    <>
      <MoreButton label={t("members.more")} entries={entries} />
      <PruneMembersDialog
        serverId={server.id}
        open={pruning}
        onClose={() => setPruning(false)}
      />
    </>
  );
}
