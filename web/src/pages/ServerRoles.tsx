// Server settings, v0.10 roles (#516): the "Rollen" editor (list and
// panel) and the role chips and picker on a member row. Every change saves
// at once, optimistic like the permission switches before it.

import { useQueryClient } from "@tanstack/react-query";
import {
  useEffect,
  useId,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";

import { useUserId } from "../auth/scope.ts";
import { fieldMessage } from "../auth/rules.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { roles as rolesCatalog } from "../i18n/catalogs/roles.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { Field } from "../components/Field.tsx";
import { ChevronIcon, LockIcon, PlusIcon } from "../components/Icons.tsx";
import { RoleDot } from "../components/RoleDot.tsx";
import { confirmAction } from "../components/confirm.ts";
import { Button } from "../components/ui/Button.tsx";
import { Checkbox } from "../components/ui/Checkbox.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { InlineStatus } from "../components/ui/InlineStatus.tsx";
import { Popover } from "../components/ui/Popover.tsx";
import { Switch } from "../components/ui/Switch.tsx";
import {
  useInlineStatus,
  type InlineStatusValue,
} from "../components/ui/useInlineStatus.ts";
import { PERMISSIONS } from "../servers/permissions.ts";
import {
  isPendingId,
  readServer,
  useCreateRole,
  useDeleteRole,
  useReorderRoles,
  useSetMemberRoles,
  useUpdateRole,
  useUpdateServer,
} from "../servers/queries.ts";
import { ROLE_NAME_MAX } from "../servers/rules.ts";
import {
  BASE_ROLE,
  OWNER_ROLE,
  ROLE_COLORS,
  actorIn,
  canMove,
  defaultRoleSelection,
  deleteLock,
  flagsOf,
  inheritedFromBase,
  moveRole,
  newRoleInput,
  outranksRole,
  ownManageOff,
  pickerRoles,
  roleColorVar,
  roleCounts,
  roleRename,
  rolesInOrder,
  rolesOf,
  switchLock,
  syncRoleName,
  toggleMemberRole,
  togglePermission,
  voiceLosses,
  type MoveDirection,
  type RoleLock,
  type RoleNameField,
} from "../servers/roles.ts";
import type {
  Member,
  Permission,
  RoleColor,
  ServerDetail,
  ServerRole,
} from "../servers/types.ts";
import { useVoiceRoster } from "../voice/roster.ts";
import "./serverRoles.css";

type Status = ReturnType<typeof useInlineStatus>;

/** How long "Gespeichert." offers "Rückgängig" after a switch or colour. */
const UNDO_MS = 10_000;

/** The success line, with its undo button for `UNDO_MS` when given one. */
function savedLine(
  message: string,
  undo?: { label: string; onClick: () => void },
): InlineStatusValue {
  return undo
    ? { tone: "success", message, action: undo, ms: UNDO_MS }
    : { tone: "success", message };
}

/** What the flag's switch writes: the role's flags after it. */
type WriteFlags = (
  permissions: Permission[],
  done: { onSuccess: () => void; onError: () => void },
) => void;

/**
 * The switches of a custom role or of "Alle Mitglieder" (`BASE_ROLE`,
 * GEL-325). A click turns the flag to the other side, asking first when that
 * cuts people from voice or turns off a `manage_server` the actor holds. The
 * line then offers to undo it, which takes the same way back.
 */
function useFlagSwitch(
  server: ServerDetail,
  target: string,
  roleName: string,
  status: Status,
  write: WriteFlags,
): (permission: Permission) => void {
  const t = useT(serverSettings);
  const tc = useT(common);
  const client = useQueryClient();
  const userId = useUserId();
  // From the cache, not this render's props: a second click before the
  // first write returns builds on the first one's optimistic flags.
  const latest = () =>
    (userId && readServer(client, userId, server.id)) || server;

  const ask = (permission: Permission): Promise<boolean> | true => {
    const now = latest();
    const label = t(
      `permission.${PERMISSIONS.find((p) => p.id === permission)!.key}.label`,
    );
    const inVoice = useVoiceRoster.getState().byServer[server.id] ?? {};
    const losses = voiceLosses(now, inVoice, target, permission);
    if (losses > 0)
      return confirmAction({
        title: t("roles.voiceOffTitle", { permission: label, role: roleName }),
        message: t("roles.voiceOffMessage", { count: losses }),
        confirmLabel: t("roles.voiceOffConfirm"),
        tone: "danger",
      });
    if (ownManageOff(actorIn(now, userId), now, target, permission))
      return confirmAction({
        title: t("roles.ownManageTitle"),
        message: t("roles.ownManageMessage"),
        confirmLabel: t("roles.ownManageConfirm"),
        tone: "danger",
      });
    return true;
  };

  /** Turns the flag `on` or off; an undo offers no undo of its own. */
  const set = async (permission: Permission, on: boolean, undo: boolean) => {
    if (!on && !(await ask(permission))) return;
    // Read again: the flag may have moved while the question was open.
    const now = latest();
    const current = flagsOf(now, target);
    if (current.includes(permission) === on) return;
    // An undo may meet a lock the switch did not have (a flag the actor
    // lost since): say it instead of sending what the server refuses.
    const lock = switchLock(actorIn(now, userId), now, target, permission);
    if (lock) {
      status.show({ tone: "error", message: t(`roles.${lock}`) });
      return;
    }
    status.clear();
    write(togglePermission(current, permission), {
      onSuccess: () =>
        status.show(
          savedLine(
            tc("saved"),
            undo
              ? undefined
              : {
                  label: t("roles.undo"),
                  onClick: () => void set(permission, !on, true),
                },
          ),
        ),
      onError: () => status.show({ tone: "error", message: tc("notSaved") }),
    });
  };

  return (permission) =>
    void set(
      permission,
      !flagsOf(latest(), target).includes(permission),
      false,
    );
}

/**
 * The list of roles (Inhaber, the custom roles, Alle Mitglieder) and the
 * panel of the chosen one. `initial` picks the first panel; by default the
 * first custom role, else Alle Mitglieder.
 */
export function RolesEditor({
  server,
  initial,
}: {
  server: ServerDetail;
  initial?: string;
}) {
  const t = useT(serverSettings);
  const tr = useT(rolesCatalog);
  const client = useQueryClient();
  const userId = useUserId();
  const create = useCreateRole(server.id);
  const reorder = useReorderRoles(server.id);
  const status = useInlineStatus();
  const list = useRef<HTMLUListElement>(null);
  // The move button last clicked and the order it was clicked in: once the
  // row has moved, its button (or the row's other one) takes the focus back.
  const moved = useRef<{ move: string; order: string } | null>(null);
  const [chosen, setChosen] = useState(
    () => initial ?? defaultRoleSelection(server),
  );
  // The new role's name field takes focus once its panel shows.
  const [focusName, setFocusName] = useState<string | null>(null);
  const custom = rolesInOrder(server);
  const counts = roleCounts(server);
  const actor = actorIn(server, userId);
  // The order names every role, so it waits for a new role's real id.
  const ordering = custom.some((r) => isPendingId(r.id));
  const order = custom.map((r) => r.id).join();
  // A deleted role (here or elsewhere) falls back to the default panel.
  const selected =
    chosen === OWNER_ROLE ||
    chosen === BASE_ROLE ||
    custom.some((role) => role.id === chosen)
      ? chosen
      : defaultRoleSelection(server);

  useEffect(() => {
    const last = moved.current;
    if (!last || last.order === order) return;
    moved.current = null;
    const [id] = last.move.split(":");
    const buttons = list.current?.querySelectorAll<HTMLButtonElement>(
      `[data-move^="${id}:"]:not(:disabled)`,
    );
    const same = [...(buttons ?? [])].find((b) => b.dataset.move === last.move);
    (same ?? buttons?.[0])?.focus();
  }, [order]);

  const move = (role: ServerRole, direction: MoveDirection) => {
    status.clear();
    // From the cache, so a second click builds on the first.
    const latest = (userId && readServer(client, userId, server.id)) || server;
    reorder.mutate(moveRole(latest, role.id, direction));
    moved.current = { move: `${role.id}:${direction}`, order };
  };

  const movable = (role: ServerRole) =>
    canMove(actor, role, "up", server) || canMove(actor, role, "down", server);
  // While any role can move, every row keeps room for the arrows, so the
  // counts line up.
  const arrows = custom.some(movable);

  const moveButtons = (role: ServerRole) => {
    const up = canMove(actor, role, "up", server);
    const down = canMove(actor, role, "down", server);
    if (!up && !down) return null;
    const button = (direction: MoveDirection, allowed: boolean) => (
      <IconButton
        label={t(direction === "up" ? "roles.moveUp" : "roles.moveDown", {
          name: role.name,
        })}
        icon={<ChevronIcon size={14} />}
        size="xs"
        className={`roles-editor__move roles-editor__move--${direction}`}
        data-move={`${role.id}:${direction}`}
        disabled={!allowed || ordering}
        onClick={() => move(role, direction)}
      />
    );
    return (
      <>
        {button("up", up)}
        {button("down", down)}
      </>
    );
  };

  const addRole = async () => {
    status.clear();
    try {
      // The role is editable once it has its real id.
      const role = await create.mutateAsync(
        newRoleInput(server, t("roles.new")),
      );
      setChosen(role.id);
      setFocusName(role.id);
    } catch {
      // The hook shows the toast and drops the row.
    }
  };

  const row = (
    id: string,
    dot: RoleColor | "owner" | "base",
    name: string,
    count: number,
    locked = false,
    moves: ReactNode = null,
  ) => (
    <li key={id} className="roles-editor__item">
      <button
        type="button"
        className="roles-editor__row"
        aria-current={id === selected ? "true" : undefined}
        disabled={isPendingId(id)}
        onClick={() => {
          status.clear();
          setChosen(id);
        }}
      >
        <RoleDot color={dot} />
        <span className="roles-editor__name">{name}</span>
        {locked ? <LockIcon size={14} className="roles-editor__lock" /> : null}
        <span className="roles-editor__count">{count}</span>
      </button>
      {arrows ? <span className="roles-editor__moves">{moves}</span> : null}
    </li>
  );

  const role = custom.find((r) => r.id === selected);
  return (
    <div className="roles-editor">
      <div className="roles-editor__side">
        <ul ref={list} className="roles-editor__list">
          {row(OWNER_ROLE, "owner", tr("owner"), counts.owner, true)}
          {custom.map((r) =>
            row(
              r.id,
              r.color,
              r.name,
              counts.roles[r.id] ?? 0,
              !outranksRole(actor, r, server),
              moveButtons(r),
            ),
          )}
          {row(BASE_ROLE, "base", tr("base"), counts.base)}
        </ul>
        <p className="roles-editor__order-hint">{t("roles.orderHint")}</p>
        <Button
          className="roles-editor__new"
          icon={<PlusIcon size={16} />}
          disabled={create.isPending}
          onClick={() => void addRole()}
        >
          {t("roles.new")}
        </Button>
      </div>
      <div className="roles-editor__panel">
        {role ? (
          <CustomRolePanel
            key={role.id}
            server={server}
            role={role}
            status={status}
            focusName={focusName === role.id}
          />
        ) : selected === OWNER_ROLE ? (
          <OwnerPanel />
        ) : (
          <BasePanel server={server} status={status} />
        )}
        <InlineStatus status={status.status} />
      </div>
    </div>
  );
}

/** The nine switches, in canonical order. */
function PermissionSwitches({
  checked,
  inherited,
  lock,
  disabled,
  onToggle,
}: {
  checked: (permission: Permission) => boolean;
  /** The flags shown on and fixed, with the note "über „Alle Mitglieder“". */
  inherited?: (permission: Permission) => boolean;
  /** Why the actor may not flip this switch: it is disabled with the note. */
  lock?: (permission: Permission) => RoleLock | null;
  disabled?: boolean;
  onToggle?: (permission: Permission) => void;
}) {
  const t = useT(serverSettings);
  const tr = useT(rolesCatalog);
  const titleId = useId();
  return (
    <div className="roles-editor__group" role="group" aria-labelledby={titleId}>
      <h4 id={titleId} className="roles-editor__label">
        {t("roles.permissionsLabel")}
      </h4>
      <div className="roles-editor__permissions">
        {PERMISSIONS.map((permission) => {
          const fixed = inherited?.(permission.id) ?? false;
          const locked = fixed || disabled ? null : lock?.(permission.id);
          const note = fixed
            ? t("roles.inherited", { role: tr("base") })
            : locked
              ? t(`roles.${locked}`)
              : null;
          return (
            <label
              key={permission.id}
              className="ui-choice-row ui-choice-row--between roles-permission"
            >
              <span className="ui-choice-text">
                {t(`permission.${permission.key}.label`)}
                <small>{t(`permission.${permission.key}.hint`)}</small>
              </span>
              {note ? (
                <span className="roles-permission__note">{note}</span>
              ) : null}
              <Switch
                checked={fixed || checked(permission.id)}
                disabled={disabled || fixed || Boolean(locked)}
                onChange={() => onToggle?.(permission.id)}
              />
            </label>
          );
        })}
      </div>
    </div>
  );
}

function PanelHeader({ title, action }: { title: string; action?: ReactNode }) {
  return (
    <div className="roles-editor__header">
      <h3>{title}</h3>
      {action}
    </div>
  );
}

function OwnerPanel() {
  const t = useT(serverSettings);
  const tr = useT(rolesCatalog);
  return (
    <>
      <PanelHeader title={tr("owner")} />
      <p className="roles-editor__text">{t("roles.ownerText")}</p>
      <PermissionSwitches checked={() => true} disabled />
    </>
  );
}

/** "Alle Mitglieder" is `member_permissions`: fixed name, no colour. */
function BasePanel({
  server,
  status,
}: {
  server: ServerDetail;
  status: Status;
}) {
  const tr = useT(rolesCatalog);
  const userId = useUserId();
  const update = useUpdateServer(server.id);
  const current = new Set<Permission>(server.member_permissions);
  const toggle = useFlagSwitch(
    server,
    BASE_ROLE,
    tr("base"),
    status,
    (member_permissions, done) => update.mutate({ member_permissions }, done),
  );

  return (
    <>
      <PanelHeader title={tr("base")} />
      <PermissionSwitches
        checked={(permission) => current.has(permission)}
        lock={(permission) =>
          switchLock(actorIn(server, userId), server, BASE_ROLE, permission)
        }
        onToggle={toggle}
      />
    </>
  );
}

function CustomRolePanel({
  server,
  role,
  status,
  focusName,
}: {
  server: ServerDetail;
  role: ServerRole;
  status: Status;
  focusName: boolean;
}) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const client = useQueryClient();
  const userId = useUserId();
  const update = useUpdateRole(server.id);
  const remove = useDeleteRole(server.id);
  const { errors, clearField, setFields, fromError } = useFormErrors();
  const [name, setName] = useState<RoleNameField>({
    text: role.name,
    synced: role.name,
  });
  // A rename elsewhere (or our own coming back) reaches an untouched field;
  // a refused name stays for its error.
  if (name.synced !== role.name && !errors.fields.name)
    setName(syncRoleName(name, role.name));
  const nameField = useRef<HTMLInputElement>(null);
  const colorId = useId();

  useEffect(() => {
    if (!focusName) return;
    nameField.current?.focus();
    nameField.current?.select();
  }, [focusName]);

  /** The role as the cache holds it now, for clicks in quick succession. */
  const latest = () =>
    ((userId && readServer(client, userId, server.id)) || server).roles.find(
      (r) => r.id === role.id,
    ) ?? role;

  const saved = {
    onSuccess: () => status.show({ tone: "success", message: tc("saved") }),
    onError: () => status.show({ tone: "error", message: tc("notSaved") }),
  } as const;

  const rename = () => {
    const change = roleRename(server, latest(), name.text);
    if (!change) return;
    if ("code" in change) {
      setFields({ name: fieldMessage("name", change.code) });
      return;
    }
    status.clear();
    update.mutate(
      { id: role.id, patch: { name: change.name } },
      {
        onSuccess: saved.onSuccess,
        onError: (error) => {
          fromError(error);
          saved.onError();
        },
      },
    );
  };

  /** Sets the colour; an undo offers no undo of its own. */
  const recolor = (color: RoleColor, undo = false) => {
    const before = latest().color;
    if (before === color) return;
    status.clear();
    update.mutate(
      { id: role.id, patch: { color } },
      {
        onSuccess: () =>
          status.show(
            savedLine(
              tc("saved"),
              undo
                ? undefined
                : {
                    label: t("roles.undo"),
                    onClick: () => recolor(before, true),
                  },
            ),
          ),
        onError: saved.onError,
      },
    );
  };

  const toggle = useFlagSwitch(
    server,
    role.id,
    role.name,
    status,
    (permissions, done) =>
      update.mutate({ id: role.id, patch: { permissions } }, done),
  );

  const deleteRole = async () => {
    if (
      await confirmAction({
        title: t("roles.deleteTitle", { name: role.name }),
        message: t("roles.deleteMessage"),
        confirmLabel: tc("delete"),
      })
    )
      remove.mutate(role.id);
  };

  const owned = new Set<Permission>(role.permissions);
  const actor = actorIn(server, userId);
  const locked = !outranksRole(actor, role, server);
  const deleteBlocked = deleteLock(actor, role, server);
  return (
    <>
      <PanelHeader
        title={role.name}
        action={
          <Button
            size="sm"
            variant="danger-outline"
            disabled={Boolean(deleteBlocked)}
            onClick={() => void deleteRole()}
          >
            {t("roles.delete")}
          </Button>
        }
      />
      {locked ? (
        <p className="roles-editor__note">
          <LockIcon size={14} />
          {t("roles.lockedRank")}
        </p>
      ) : deleteBlocked ? (
        <p className="roles-editor__note">{t(`roles.${deleteBlocked}`)}</p>
      ) : null}
      <form
        className="roles-editor__name-form"
        noValidate
        onSubmit={(event) => {
          event.preventDefault();
          rename();
        }}
      >
        <Field
          ref={nameField}
          id={`role-name-${role.id}`}
          label={t("roles.nameLabel")}
          type="text"
          maxLength={ROLE_NAME_MAX}
          value={name.text}
          disabled={locked}
          onChange={(event) => {
            const text = event.target.value;
            setName((field) => ({ ...field, text }));
            clearField("name");
          }}
          onBlur={rename}
          error={errors.fields.name}
          hint={t("roles.nameHint")}
        />
      </form>
      <div
        className="roles-editor__group"
        role="radiogroup"
        aria-labelledby={colorId}
      >
        <h4 id={colorId} className="roles-editor__label">
          {t("roles.colorLabel")}
        </h4>
        <div className="roles-editor__swatches">
          {ROLE_COLORS.map((color) => (
            <input
              key={color}
              type="radio"
              name={`role-color-${role.id}`}
              className="role-swatch"
              style={{ background: roleColorVar(color) } as CSSProperties}
              aria-label={t(`roles.colorName.${color}`)}
              title={t(`roles.colorName.${color}`)}
              checked={role.color === color}
              disabled={locked}
              onChange={() => recolor(color)}
            />
          ))}
        </div>
      </div>
      <PermissionSwitches
        checked={(permission) => owned.has(permission)}
        inherited={(permission) => inheritedFromBase(server, permission)}
        lock={(permission) => switchLock(actor, server, role.id, permission)}
        disabled={locked}
        onToggle={toggle}
      />
    </>
  );
}

/** A member's custom roles as chips (dot and name), for every viewer. */
export function MemberRoleChips({
  server,
  member,
}: {
  server: ServerDetail;
  member: Member;
}) {
  const held = rolesOf(member, server);
  if (held.length === 0) return null;
  return (
    <ul className="role-chips">
      {held.map((role) => (
        <li key={role.id} className="role-chip">
          <RoleDot color={role.color} />
          {role.name}
        </li>
      ))}
    </ul>
  );
}

/**
 * The dashed "+" on a member row (with `manage_server`): a checklist of the
 * custom roles that saves each click at once and stays open, and a link to
 * the Rollen section.
 */
export function MemberRolePicker({
  server,
  member,
  onManage,
}: {
  server: ServerDetail;
  member: Member;
  onManage: () => void;
}) {
  const t = useT(serverSettings);
  const client = useQueryClient();
  const userId = useUserId();
  const assign = useSetMemberRoles(server.id);
  const button = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const label = t("members.rolesFor", { name: member.name });
  const rows = pickerRoles(actorIn(server, userId), member, server);

  const toggle = (id: string) => {
    // From the cache, so a second click builds on the first.
    const latest = (userId && readServer(client, userId, server.id)) || server;
    const current =
      latest.members.find((m) => m.user_id === member.user_id) ?? member;
    assign.mutate({
      userId: member.user_id,
      roleIds: toggleMemberRole(current.role_ids, id),
    });
  };

  return (
    <>
      <IconButton
        ref={button}
        label={label}
        icon={<PlusIcon size={14} />}
        size="xs"
        className="role-picker-button"
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => setOpen((value) => !value)}
      />
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchor={button}
        label={label}
        placement="bottom-end"
        className="role-picker"
      >
        <p className="role-picker__title">{label}</p>
        {server.roles.length === 0 ? (
          <p className="role-picker__empty">{t("members.noRoles")}</p>
        ) : (
          <div className="role-picker__list">
            {rows.map(({ role, held, locked }) => (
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
