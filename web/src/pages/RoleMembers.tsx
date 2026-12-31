// Server settings › Rollen › Mitglieder: who holds a role (GEL-88).

import { useRef, useState } from "react";

import { useUserId } from "../auth/scope.ts";
import { Avatar } from "../components/Avatar.tsx";
import { latePicture } from "../components/latePicture.ts";
import { CloseIcon, PlusIcon } from "../components/Icons.tsx";
import { Button } from "../components/ui/Button.tsx";
import { Checkbox } from "../components/ui/Checkbox.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { Input } from "../components/ui/Input.tsx";
import { Popover } from "../components/ui/Popover.tsx";
import { useT } from "../i18n/catalog.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { memberPicture } from "../people/displayName.ts";
import { useSetRoleMembers } from "../servers/queries.ts";
import {
  ROLE_MEMBERS_MAX,
  actorIn,
  addLock,
  removeLock,
  roleCandidates,
  roleHolders,
  toggleId,
} from "../servers/roles.ts";
import type { Member, ServerDetail, ServerRole } from "../servers/types.ts";

/**
 * The Mitglieder tab of a custom role: who holds it, each with a remove
 * button, and "Mitglieder hinzufügen", a checklist of the others that adds
 * the ones checked in one request. Locked as the rank rules say.
 */
export function RoleMembers({
  server,
  role,
}: {
  server: ServerDetail;
  role: ServerRole;
}) {
  const t = useT(serverSettings);
  const userId = useUserId();
  const change = useSetRoleMembers(server.id);
  const button = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [picked, setPicked] = useState<string[]>([]);
  const actor = actorIn(server, userId);
  const holders = roleHolders(role, server);
  const candidates = roleCandidates(role, server, query);
  const adding = addLock(actor, role, server);
  const full = picked.length >= ROLE_MEMBERS_MAX;

  const close = () => {
    setOpen(false);
    setQuery("");
    setPicked([]);
  };

  const add = () => {
    // Who took the role or left meanwhile is not sent: one gone member
    // would fail the whole request.
    const addable = new Set(
      roleCandidates(role, server, "").map((member) => member.user_id),
    );
    const ids = picked.filter((id) => addable.has(id));
    close();
    if (ids.length > 0)
      change.mutate({ roleId: role.id, add: ids, remove: [] });
  };

  const remove = (member: Member) =>
    change.mutate({ roleId: role.id, add: [], remove: [member.user_id] });

  return (
    <>
      <div className="role-members__bar">
        <Button
          ref={button}
          size="sm"
          icon={<PlusIcon size={16} />}
          aria-haspopup="dialog"
          aria-expanded={open}
          disabled={adding !== null}
          onClick={() => (open ? close() : setOpen(true))}
        >
          {t("roles.addMembers")}
        </Button>
        {adding === "notHeld" ? (
          <span className="roles-permission__note">{t("roles.notHeld")}</span>
        ) : null}
      </div>
      {holders.length === 0 ? (
        <p className="roles-editor__text">{t("roles.noHolders")}</p>
      ) : (
        <ul className="role-members">
          {holders.map((member, index) => {
            const lock = removeLock(actor, role, member, server);
            return (
              <li key={member.user_id} className="role-members__row">
                <Avatar
                  id={member.user_id}
                  name={member.name}
                  url={memberPicture(member)}
                  decorative
                  lazy={latePicture(index)}
                />
                <span className="role-members__name">{member.name}</span>
                {lock === "ownManageServer" ? (
                  <span className="roles-permission__note">
                    {t("roles.ownManageServer")}
                  </span>
                ) : null}
                <IconButton
                  label={t("roles.removeMember", { name: member.name })}
                  icon={<CloseIcon size={14} />}
                  size="xs"
                  disabled={lock !== null}
                  onClick={() => remove(member)}
                />
              </li>
            );
          })}
        </ul>
      )}
      <Popover
        open={open}
        onClose={close}
        anchor={button}
        label={t("roles.addMembers")}
        placement="bottom-start"
        className="role-members-add"
      >
        <Input
          type="search"
          placeholder={t("roles.searchMembers")}
          aria-label={t("roles.searchMembers")}
          value={query}
          onChange={(event) => setQuery(event.target.value)}
        />
        {candidates.length === 0 ? (
          <p className="role-members-add__note">{t("roles.noCandidates")}</p>
        ) : (
          <div className="role-members-add__list">
            {candidates.map((member, index) => {
              const checked = picked.includes(member.user_id);
              return (
                <Checkbox
                  key={member.user_id}
                  className="role-members-add__row"
                  label={
                    <span className="role-members-add__person">
                      <Avatar
                        id={member.user_id}
                        name={member.name}
                        url={memberPicture(member)}
                        decorative
                        lazy={latePicture(index)}
                      />
                      {member.name}
                    </span>
                  }
                  checked={checked}
                  disabled={!checked && full}
                  onChange={() =>
                    setPicked((ids) => toggleId(ids, member.user_id))
                  }
                />
              );
            })}
          </div>
        )}
        {full ? (
          <p className="role-members-add__note">
            {t("roles.addMax", { max: ROLE_MEMBERS_MAX })}
          </p>
        ) : null}
        <Button
          variant="primary"
          size="sm"
          className="role-members-add__confirm"
          disabled={picked.length === 0}
          onClick={add}
        >
          {picked.length > 0
            ? t("roles.addCount", { count: picked.length })
            : t("roles.add")}
        </Button>
      </Popover>
    </>
  );
}
