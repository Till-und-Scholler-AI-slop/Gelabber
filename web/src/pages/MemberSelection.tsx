// Server settings › Mitglieder: several selected members at once (GEL-121).
// The bar bans or removes them (`moderate_members`) or gives them one role
// (`manage_server`), each in one request; the server names whom it refused.

import { useId, useState, type FormEvent } from "react";

import { useUserId } from "../auth/scope.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { RemovalDialog, type Answer } from "../components/MemberActions.tsx";
import { Modal } from "../components/Modal.tsx";
import { Button } from "../components/ui/Button.tsx";
import { FormField } from "../components/ui/FormField.tsx";
import { InlineStatus } from "../components/ui/InlineStatus.tsx";
import { Select } from "../components/ui/Select.tsx";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import { can } from "../servers/permissions.ts";
import {
  useBanMembers,
  useKickMembers,
  useSetRoleMembers,
} from "../servers/queries.ts";
import { actorIn, addLock, rolesInOrder } from "../servers/roles.ts";
import type { Member, ServerDetail } from "../servers/types.ts";

type Bulk = "ban" | "kick" | "roles";

/**
 * "{n} ausgewählt" and its buttons while members are selected, and the
 * line that names whom the last call refused, which stays after the
 * selection clears.
 */
export function MemberSelectionBar({
  server,
  chosen,
  onClear,
}: {
  server: ServerDetail;
  chosen: readonly Member[];
  onClear: () => void;
}) {
  const t = useT(serverSettings);
  const userId = useUserId();
  const moderate = can(server, "moderate_members");
  const banMembers = useBanMembers(server.id);
  const kickMembers = useKickMembers(server.id);
  const assign = useSetRoleMembers(server.id);
  const [asking, setAsking] = useState<Bulk | null>(null);
  const status = useInlineStatus();
  const actor = actorIn(server, userId);
  const roles = can(server, "manage_server")
    ? rolesInOrder(server).filter((role) => !addLock(actor, role, server))
    : [];
  const busy =
    banMembers.isPending || kickMembers.isPending || assign.isPending;
  const userIds = chosen.map((member) => member.user_id);
  const names = chosen.map((member) => member.name);

  /** The selection clears; the refused, named as they were selected. */
  const settle =
    (asked: readonly Member[]) =>
    ({ refused }: { refused: readonly string[] }) => {
      onClear();
      const left = asked
        .filter((member) => refused.includes(member.user_id))
        .map((member) => member.name);
      if (left.length > 0)
        status.show({
          tone: "error",
          message: t("members.refused", { names: left.join(", ") }),
        });
      else status.clear();
    };

  const remove = ({ reason, deleteMessagesSeconds }: Answer) => {
    const onSuccess = settle(chosen);
    if (asking === "ban")
      banMembers.mutate(
        { userIds, reason, deleteMessagesSeconds },
        { onSuccess },
      );
    else if (asking === "kick")
      kickMembers.mutate({ userIds, reason }, { onSuccess });
    setAsking(null);
  };

  const give = (roleId: string) => {
    assign.mutate(
      { roleId, add: userIds, remove: [] },
      {
        onSuccess: () => {
          onClear();
          status.clear();
        },
      },
    );
    setAsking(null);
  };

  return (
    <>
      {chosen.length > 0 ? (
        <div
          className="server-settings-selection"
          role="group"
          aria-label={t("members.selectionLabel")}
        >
          <span className="server-settings-selection__count">
            {t("members.selected", { count: chosen.length })}
          </span>
          {moderate ? (
            <>
              <Button
                size="sm"
                variant="danger"
                disabled={busy}
                onClick={() => setAsking("ban")}
              >
                {t("members.bulkBan")}
              </Button>
              <Button
                size="sm"
                variant="danger-outline"
                disabled={busy}
                onClick={() => setAsking("kick")}
              >
                {t("members.bulkKick")}
              </Button>
            </>
          ) : null}
          {roles.length > 0 ? (
            <Button
              size="sm"
              disabled={busy}
              onClick={() => setAsking("roles")}
            >
              {t("members.bulkRoles")}
            </Button>
          ) : null}
          <Button size="sm" variant="ghost" onClick={onClear}>
            {t("members.clearSelection")}
          </Button>
        </div>
      ) : null}
      <InlineStatus status={status.status} />
      <RemovalDialog
        removal={asking === "ban" || asking === "kick" ? asking : null}
        title={
          asking === "kick"
            ? t("members.bulkKickTitle", { count: chosen.length })
            : t("members.bulkBanTitle", { count: chosen.length })
        }
        names={names}
        onClose={() => setAsking(null)}
        onConfirm={remove}
      />
      <RoleDialog
        open={asking === "roles"}
        roles={roles}
        names={names}
        onClose={() => setAsking(null)}
        onConfirm={give}
      />
    </>
  );
}

/** "Rollen zuweisen": one role the caller may give, for every selected. */
function RoleDialog({
  open,
  roles,
  names,
  onClose,
  onConfirm,
}: {
  open: boolean;
  roles: readonly { id: string; name: string }[];
  names: readonly string[];
  onClose: () => void;
  onConfirm: (roleId: string) => void;
}) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const formId = useId();
  const fieldId = useId();
  const [picked, setPicked] = useState("");
  // A role deleted meanwhile, or none picked yet: the first one.
  const roleId = roles.some((role) => role.id === picked)
    ? picked
    : (roles[0]?.id ?? "");
  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (roleId) onConfirm(roleId);
  };
  return (
    <Modal
      open={open}
      onClose={onClose}
      title={t("members.bulkRoles")}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {tc("cancel")}
          </Button>
          <Button type="submit" form={formId} variant="primary">
            {t("members.assign")}
          </Button>
        </>
      }
    >
      <form
        id={formId}
        onSubmit={onSubmit}
        className="flex flex-col gap-4"
        noValidate
      >
        <ul className="removal-names">
          {names.map((name, at) => (
            <li key={at}>{name}</li>
          ))}
        </ul>
        <FormField id={fieldId} label={t("members.bulkRole")}>
          <Select
            id={fieldId}
            value={roleId}
            onChange={(event) => setPicked(event.target.value)}
          >
            {roles.map((role) => (
              <option key={role.id} value={role.id}>
                {role.name}
              </option>
            ))}
          </Select>
        </FormField>
      </form>
    </Modal>
  );
}
