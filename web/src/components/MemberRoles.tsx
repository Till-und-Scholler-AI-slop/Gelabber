// A member's custom roles: the chips every viewer sees, and the picker
// that assigns them (with `manage_server`), on a row of Server settings ›
// Mitglieder and in the member's profile (GEL-88).

import { useQueryClient } from "@tanstack/react-query";
import { useRef, useState } from "react";

import { useUserId } from "../auth/scope.ts";
import { useT } from "../i18n/catalog.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import {
  isPendingId,
  readServer,
  useSetMemberRoles,
} from "../servers/queries.ts";
import { matchesQuery } from "../people/nameSearch.ts";
import {
  ROLE_SEARCH_FROM,
  actorIn,
  pickerRoles,
  rolesOf,
  toggleId,
} from "../servers/roles.ts";
import type { Member, ServerDetail } from "../servers/types.ts";
import { PlusIcon } from "./Icons.tsx";
import { RoleDot } from "./RoleDot.tsx";
import { Button } from "./ui/Button.tsx";
import { Checkbox } from "./ui/Checkbox.tsx";
import { IconButton } from "./ui/IconButton.tsx";
import { Input } from "./ui/Input.tsx";
import { Popover } from "./ui/Popover.tsx";
import "./memberRoles.css";

/** Custom roles as chips (dot and name), for every viewer: a member's, or
 * those an invite link gives (GEL-127). */
export function RoleChips({
  server,
  roleIds,
}: {
  server: ServerDetail;
  roleIds: readonly string[];
}) {
  const shown = rolesOf({ role_ids: roleIds }, server);
  if (shown.length === 0) return null;
  return (
    <ul className="role-chips">
      {shown.map((role) => (
        <li key={role.id} className="role-chip">
          <RoleDot color={role.color} />
          {role.name}
        </li>
      ))}
    </ul>
  );
}

/**
 * A checklist of the custom roles that saves each click at once and stays
 * open, and a link to the Rollen section. `trigger` is what opens it: the
 * dashed "+" on a member row, or the "Rollen bearbeiten" button of the
 * profile.
 */
export function MemberRolePicker({
  server,
  member,
  onManage,
  trigger = "plus",
}: {
  server: ServerDetail;
  member: Member;
  onManage: () => void;
  trigger?: "plus" | "button";
}) {
  const t = useT(serverSettings);
  const client = useQueryClient();
  const userId = useUserId();
  const assign = useSetMemberRoles(server.id);
  const button = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const label = t("members.rolesFor", { name: member.name });
  const rows = pickerRoles(actorIn(server, userId), member, server);
  const searchable = rows.length >= ROLE_SEARCH_FROM;
  const shown = searchable
    ? rows.filter(({ role }) => matchesQuery(role.name, query))
    : rows;

  const toggle = (id: string) => {
    // From the cache, so a second click builds on the first.
    const latest = (userId && readServer(client, userId, server.id)) || server;
    const current =
      latest.members.find((m) => m.user_id === member.user_id) ?? member;
    assign.mutate({
      userId: member.user_id,
      roleIds: toggleId(current.role_ids, id),
    });
  };

  const opener = {
    ref: button,
    "aria-haspopup": "dialog",
    "aria-expanded": open,
    onClick: () => setOpen((value) => !value),
  } as const;

  return (
    <>
      {trigger === "plus" ? (
        <IconButton
          {...opener}
          label={label}
          icon={<PlusIcon size={14} />}
          size="xs"
          className="role-picker-button"
        />
      ) : (
        <Button {...opener} size="sm">
          {t("members.editRoles")}
        </Button>
      )}
      <Popover
        open={open}
        onClose={() => {
          setOpen(false);
          setQuery("");
        }}
        anchor={button}
        label={label}
        placement="bottom-end"
        className="role-picker"
      >
        <p className="role-picker__title">{label}</p>
        {searchable ? (
          <Input
            type="search"
            className="role-picker__search"
            placeholder={t("members.searchRoles")}
            aria-label={t("members.searchRoles")}
            value={query}
            onChange={(event) => setQuery(event.target.value)}
          />
        ) : null}
        {server.roles.length === 0 ? (
          <p className="role-picker__empty">{t("members.noRoles")}</p>
        ) : searchable && shown.length === 0 ? (
          <p className="role-picker__empty">{t("members.noRoleFound")}</p>
        ) : (
          <div className="role-picker__list">
            {shown.map(({ role, held, locked }) => (
              <Checkbox
                key={role.id}
                className="role-picker__row"
                label={
                  <span className="role-picker__role">
                    <RoleDot color={role.color} />
                    {role.name}
                  </span>
                }
                checked={held}
                disabled={locked || isPendingId(role.id)}
                onChange={() => toggle(role.id)}
              />
            ))}
          </div>
        )}
        <hr className="role-picker__divider" />
        <button
          type="button"
          className="role-picker__manage"
          onClick={() => {
            setOpen(false);
            onManage();
          }}
        >
          {t("members.manageRoles")}
        </button>
      </Popover>
    </>
  );
}
