// Who sees a channel or a category, and who writes or speaks there, in their
// dialogs (GEL-92, GEL-95, GEL-99): "Privat" with the roles and members let
// in, and a field drawn like a select with the roles that write.

import { useId, useRef, useState } from "react";

import { useT } from "../i18n/catalog.ts";
import { roles as rolesCatalog } from "../i18n/catalogs/roles.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { isPendingId } from "../servers/queries.ts";
import {
  ACCESS_MEMBERS_MAX,
  accessCandidates,
  accessChannel,
  BASE_ROLE,
  membersWhoSee,
  NONE_LEFT,
  noneLeft,
  roleListSummary,
  rolesInOrder,
  seesAll,
  toggleAccess,
  toggleAccessMember,
  toggleId,
  type AccessSelection,
  type LimitedAccess,
} from "../servers/roles.ts";
import type { Member, ServerDetail } from "../servers/types.ts";
import { Avatar } from "./Avatar.tsx";
import { ChevronIcon, CloseIcon, CrownIcon, PlusIcon } from "./Icons.tsx";
import { RoleDot } from "./RoleDot.tsx";
import { SwitchRow } from "./SettingsRows.tsx";
import { Button } from "./ui/Button.tsx";
import { Checkbox } from "./ui/Checkbox.tsx";
import { FormField } from "./ui/FormField.tsx";
import { IconButton } from "./ui/IconButton.tsx";
import { Input } from "./ui/Input.tsx";
import { Popover } from "./ui/Popover.tsx";
import "./channelAccess.css";
import { memberPicture } from "../people/displayName.ts";

/** A category has one list for who writes and who speaks in its new
 * channels. */
const LABEL = {
  write: "channel.writeLabel",
  speak: "channel.speakLabel",
  talk: "category.talkLabel",
} as const;

/** "Privat": off, everyone sees it. On, the owner and administrators, the
 * roles ticked and, in a channel, single members. */
export function ChannelPrivate({
  server,
  of = "channel",
  value,
  onChange,
}: {
  server: People;
  /** A category has no single members. */
  of?: "channel" | "category";
  value: AccessSelection;
  onChange: (next: AccessSelection) => void;
}) {
  const t = useT(servers);
  const tr = useT(rolesCatalog);
  // Switched off and on again, the choice is back.
  const [last, setLast] = useState<LimitedAccess>(
    value ?? { roles: [], members: [] },
  );
  const change = (next: LimitedAccess) => {
    setLast(next);
    onChange(next);
  };
  return (
    <div className="channel-private">
      <SwitchRow
        label={t("channel.private")}
        checked={value !== null}
        onChange={(on) => onChange(on ? last : null)}
      />
      {value === null ? null : (
        <>
          <div role="group" aria-label={t("channel.accessLabel")}>
            <Checkbox
              className="channel-access__row"
              label={
                <span className="channel-access__role">
                  <RoleDot color="owner" />
                  {tr("owner")}
                </span>
              }
              checked
              disabled
              readOnly
            />
            <RoleRows
              server={server}
              held={value.roles}
              onToggle={(id) =>
                change({ ...value, roles: toggleId(value.roles, id) })
              }
            />
          </div>
          {of === "channel" ? (
            <>
              <ChannelAccessMembers
                server={server}
                value={value}
                onChange={change}
              />
              <ChannelSeenBy server={server} value={value} />
            </>
          ) : null}
        </>
      )}
    </div>
  );
}

function RoleRows({
  server,
  held,
  onToggle,
}: {
  server: Pick<ServerDetail, "roles">;
  held: readonly string[];
  onToggle: (id: string) => void;
}) {
  const t = useT(servers);
  return rolesInOrder(server).map((role) => (
    <Checkbox
      key={role.id}
      className="channel-access__row"
      label={
        <span className="channel-access__role">
          <RoleDot color={role.color} />
          {role.name}
        </span>
      }
      description={
        role.self_assignable ? t("channel.roleSelfAssignable") : null
      }
      checked={held.includes(role.id)}
      disabled={isPendingId(role.id)}
      onChange={() => onToggle(role.id)}
    />
  ));
}

export function ChannelAccessField({
  server,
  list,
  value,
  onChange,
}: {
  server: Pick<ServerDetail, "roles" | "members">;
  list: keyof typeof LABEL;
  value: AccessSelection;
  onChange: (next: AccessSelection) => void;
}) {
  const t = useT(servers);
  const tr = useT(rolesCatalog);
  const id = useId();
  const valueId = `${id}-value`;
  const button = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const label = t(LABEL[list]);

  return (
    <FormField id={id} label={label}>
      <span className="ui-select">
        <button
          ref={button}
          id={id}
          type="button"
          className="ui-field channel-access-trigger"
          aria-haspopup="dialog"
          aria-expanded={open}
          aria-describedby={valueId}
          onClick={() => setOpen((was) => !was)}
        >
          <span id={valueId} className="channel-access-value">
            {roleListSummary(
              list === "speak" ? "speak" : "write",
              value,
              server,
            )}
          </span>
        </button>
        <ChevronIcon size={14} />
      </span>
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchor={button}
        label={label}
        className="channel-access"
        matchAnchorWidth
      >
        <div className="channel-access__list">
          <Checkbox
            className="channel-access__row"
            label={
              <span className="channel-access__role">
                <RoleDot color="base" />
                {tr("everyoneWhoSees")}
              </span>
            }
            checked={value === null}
            onChange={() => onChange(toggleAccess(value, BASE_ROLE))}
          />
          <Checkbox
            className="channel-access__row"
            label={
              <span className="channel-access__role">
                <RoleDot color="owner" />
                {tr("adminsOnly")}
              </span>
            }
            checked={noneLeft(value)}
            onChange={() => onChange(toggleAccess(value, NONE_LEFT))}
          />
          <RoleRows
            server={server}
            held={value?.roles ?? []}
            onToggle={(role) => onChange(toggleAccess(value, role))}
          />
        </div>
      </Popover>
    </FormField>
  );
}

/** Rows a list of members draws at most; the rest are counted. */
const SHOWN = 50;

type People = Pick<
  ServerDetail,
  "owner_id" | "members" | "roles" | "member_permissions"
>;

/**
 * "Einzelne Mitglieder" (GEL-99): the members a limited channel is opened
 * to apart from its roles, each with a remove button, and "Mitglied
 * hinzufügen", a search over the members who would not see it otherwise.
 */
function ChannelAccessMembers({
  server,
  value,
  onChange,
}: {
  server: People;
  value: LimitedAccess;
  onChange: (next: LimitedAccess) => void;
}) {
  const t = useT(servers);
  const id = useId();
  const button = useRef<HTMLButtonElement>(null);
  const search = useRef<HTMLInputElement>(null);
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  // Members who left since are not shown, and not sent.
  const added = value.members.flatMap(
    (userId) => server.members.find((m) => m.user_id === userId) ?? [],
  );
  const candidates = accessCandidates(value, server, query);
  const full = value.members.length >= ACCESS_MEMBERS_MAX;
  const close = () => {
    setOpen(false);
    setQuery("");
  };

  return (
    <div
      className="channel-members"
      role="group"
      aria-labelledby={`${id}-label`}
    >
      <span id={`${id}-label`} className="ui-label">
        {t("channel.membersLabel")}
      </span>
      {added.length > 0 ? (
        <ul className="channel-members__list">
          {added.map((member) => (
            <li key={member.user_id} className="channel-members__row">
              <Avatar
                id={member.user_id}
                name={member.name}
                url={memberPicture(member)}
                decorative
              />
              <span className="channel-members__name">{member.name}</span>
              <IconButton
                label={t("channel.removeMember", { name: member.name })}
                icon={<CloseIcon size={14} />}
                size="xs"
                onClick={() =>
                  onChange(toggleAccessMember(value, member.user_id))
                }
              />
            </li>
          ))}
        </ul>
      ) : null}
      <div className="channel-members__bar">
        <Button
          ref={button}
          size="sm"
          icon={<PlusIcon size={16} />}
          aria-haspopup="dialog"
          aria-expanded={open}
          disabled={full}
          onClick={() => (open ? close() : setOpen(true))}
        >
          {t("channel.addMember")}
        </Button>
        {full ? (
          <span className="channel-members__note">
            {t("channel.membersMax", { max: ACCESS_MEMBERS_MAX })}
          </span>
        ) : null}
      </div>
      <Popover
        open={open && !full}
        onClose={close}
        anchor={button}
        label={t("channel.addMember")}
        placement="bottom-start"
        className="channel-members-add"
      >
        <Input
          ref={search}
          type="search"
          placeholder={t("channel.searchMembers")}
          aria-label={t("channel.searchMembers")}
          value={query}
          onChange={(event) => setQuery(event.target.value)}
        />
        {candidates.length === 0 ? (
          <p className="channel-members__note">{t("channel.noCandidates")}</p>
        ) : (
          <div className="channel-members-add__list">
            {candidates.slice(0, SHOWN).map((member) => (
              <button
                key={member.user_id}
                type="button"
                className="channel-members-add__row"
                onClick={() => {
                  const next = toggleAccessMember(value, member.user_id);
                  onChange(next);
                  // The last one there is room for: nothing more to add.
                  if (next.members.length >= ACCESS_MEMBERS_MAX) close();
                  // The row goes away with the add: stay in the search.
                  else search.current?.focus();
                }}
              >
                <Avatar
                  id={member.user_id}
                  name={member.name}
                  url={memberPicture(member)}
                  decorative
                />
                {member.name}
              </button>
            ))}
            <More count={candidates.length - SHOWN} />
          </div>
        )}
      </Popover>
    </div>
  );
}

/** Who sees the channel with the choice so far (GEL-99): how many, and
 * behind it their names, the owner and the administrators first and marked. */
function ChannelSeenBy({
  server,
  value,
}: {
  server: People;
  value: LimitedAccess;
}) {
  const t = useT(servers);
  const seeing = membersWhoSee(server, accessChannel(value));
  const marked = seeing.map((member) => ({
    member,
    mark: seesAll(member, server),
  }));
  const rank = { owner: 0, admin: 1 } as const;
  marked.sort(
    (a, b) => (a.mark ? rank[a.mark] : 2) - (b.mark ? rank[b.mark] : 2),
  );
  return (
    <details className="channel-seen-by">
      <summary>
        {t("channel.seenCount", { count: seeing.length })}
        <ChevronIcon size={14} />
      </summary>
      <ul className="channel-seen-by__list">
        {marked.slice(0, SHOWN).map(({ member, mark }) => (
          <SeenByRow key={member.user_id} member={member} mark={mark} />
        ))}
        {seeing.length > SHOWN ? (
          <li>
            <More count={seeing.length - SHOWN} />
          </li>
        ) : null}
      </ul>
    </details>
  );
}

function SeenByRow({
  member,
  mark,
}: {
  member: Member;
  mark: "owner" | "admin" | null;
}) {
  const tr = useT(rolesCatalog);
  return (
    <li className="channel-seen-by__row">
      <Avatar
        id={member.user_id}
        name={member.name}
        url={memberPicture(member)}
        decorative
      />
      <span className="channel-seen-by__name">
        {member.name}
        {mark === "owner" ? (
          <span
            className="channel-seen-by__owner"
            role="img"
            aria-label={tr("owner")}
            title={tr("owner")}
          >
            <CrownIcon size={14} />
          </span>
        ) : null}
      </span>
      {mark === "admin" ? (
        <span className="channel-seen-by__mark">{tr("admin")}</span>
      ) : null}
    </li>
  );
}

/** "und {n} weitere" under a list cut at `SHOWN` rows. */
function More({ count }: { count: number }) {
  const t = useT(servers);
  if (count <= 0) return null;
  return (
    <p className="channel-seen-by__more">
      {t("channel.seenByMore", { count })}
    </p>
  );
}
