// A channel's role lists in "Kanal erstellen" and "Kanal bearbeiten":
// "Zugriff" (v0.10 roles, #516), and "Schreiben" or "Sprechen" (GEL-92),
// and a category's in its dialog (GEL-95). A field drawn like the
// "Kategorie" select that opens a checklist of everyone ("Alle
// Mitglieder", "Alle, die den Kanal sehen"), who is left without roles
// ("Nur Inhaber", "Nur Administratoren", GEL-99) and the server's roles,
// with the way to the roles in the server settings.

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
  type AccessSelection,
  type LimitedAccess,
  type RoleList,
} from "../servers/roles.ts";
import type { Member, ServerDetail } from "../servers/types.ts";
import { Avatar } from "./Avatar.tsx";
import { ChevronIcon, CloseIcon, CrownIcon, PlusIcon } from "./Icons.tsx";
import { RoleDot } from "./RoleDot.tsx";
import { Button } from "./ui/Button.tsx";
import { Checkbox } from "./ui/Checkbox.tsx";
import { FormField } from "./ui/FormField.tsx";
import { IconButton } from "./ui/IconButton.tsx";
import { Input } from "./ui/Input.tsx";
import { Popover } from "./ui/Popover.tsx";
import "./channelAccess.css";
import { memberPicture } from "../people/displayName.ts";

const COPY = {
  channel: {
    see: { label: "channel.accessLabel", hint: "channel.accessHint" },
    write: { label: "channel.writeLabel", hint: "channel.writeHint" },
    speak: { label: "channel.speakLabel", hint: "channel.speakHint" },
  },
  // A category's lists, which its new channels start with (GEL-95): one
  // list for who writes in its text and speaks in its voice channels.
  category: {
    see: { label: "channel.accessLabel", hint: "category.accessHint" },
    write: { label: "category.talkLabel", hint: "category.talkHint" },
    speak: { label: "category.talkLabel", hint: "category.talkHint" },
  },
} as const satisfies Record<string, Record<RoleList, object>>;

export function ChannelAccessField({
  server,
  of = "channel",
  list,
  value,
  onChange,
  onManageRoles,
}: {
  server: Pick<ServerDetail, "id" | "roles" | "members">;
  /** Whose lists: a channel's, or a category's for its new channels. */
  of?: keyof typeof COPY;
  list: RoleList;
  value: AccessSelection;
  onChange: (next: AccessSelection) => void;
  /** Opens Server settings > Rollen; absent where the caller does not see
   * that section, and the hint is plain text. */
  onManageRoles?: () => void;
}) {
  const t = useT(servers);
  const tr = useT(rolesCatalog);
  const id = useId();
  const valueId = `${id}-value`;
  const button = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const roles = rolesInOrder(server);
  const held = new Set(value?.roles ?? []);
  const summary = roleListSummary(list, value, server);
  const copy = COPY[of][list];
  const label = t(copy.label);

  return (
    <FormField id={id} label={label} hint={t(copy.hint)}>
      <span className="ui-select">
        <button
          ref={button}
          id={id}
          type="button"
          className="ui-field channel-access-trigger"
          aria-haspopup="dialog"
          aria-expanded={open}
          aria-describedby={`${valueId} ${id}-hint`}
          onClick={() => setOpen((was) => !was)}
        >
          <span id={valueId} className="channel-access-value">
            {summary}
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
                {tr(list === "see" ? "base" : "everyoneWhoSees")}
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
                {tr(list === "see" ? "ownerOnly" : "adminsOnly")}
              </span>
            }
            checked={noneLeft(value)}
            onChange={() => onChange(toggleAccess(value, NONE_LEFT))}
          />
          {roles.map((role) => (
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
              checked={held.has(role.id)}
              disabled={isPendingId(role.id)}
              onChange={() => onChange(toggleAccess(value, role.id))}
            />
          ))}
        </div>
        <p className="channel-access__roles-hint">
          {onManageRoles ? (
            <a
              href={`/s/${server.id}/settings#server-settings-rollen`}
              onClick={(event) => {
                event.preventDefault();
                setOpen(false);
                onManageRoles();
              }}
            >
              {t("channel.rolesInSettings")}
            </a>
          ) : (
            t("channel.rolesInSettings")
          )}
        </p>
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
export function ChannelAccessMembers({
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

/**
 * "Sehen den Kanal" (GEL-99): who sees the channel with the choice so far,
 * the owner and the administrators first and marked, or "Alle {n}
 * Mitglieder" while it is open to everyone.
 */
export function ChannelSeenBy({
  server,
  value,
}: {
  server: People;
  value: AccessSelection;
}) {
  const t = useT(servers);
  const id = useId();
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
    <div className="channel-seen-by">
      <span id={`${id}-label`} className="ui-label">
        {t("channel.seenBy")}
        {value === null ? null : ` (${seeing.length})`}
      </span>
      {value === null ? (
        <p className="channel-seen-by__everyone">
          {t("channel.seenByEveryone", { count: seeing.length })}
        </p>
      ) : (
        <ul className="channel-seen-by__list" aria-labelledby={`${id}-label`}>
          {marked.slice(0, SHOWN).map(({ member, mark }) => (
            <SeenByRow key={member.user_id} member={member} mark={mark} />
          ))}
          {seeing.length > SHOWN ? (
            <li>
              <More count={seeing.length - SHOWN} />
            </li>
          ) : null}
        </ul>
      )}
    </div>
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
