// Server settings, v0.10 roles (#516): the "Rollen" editor (list and
// panel); a custom role's panel also lists who holds it (GEL-88), which
// channels it opens and "Als diese Rolle ansehen" (GEL-110). Every
// change saves at once, optimistic like the permission switches before it.

import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";

import { useUserId } from "../auth/scope.ts";
import { fieldMessage } from "../auth/rules.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { roles as rolesCatalog } from "../i18n/catalogs/roles.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { Avatar } from "../components/Avatar.tsx";
import { Field } from "../components/Field.tsx";
import {
  ChevronIcon,
  CloseIcon,
  HashIcon,
  LockIcon,
  PlusIcon,
  SpeakerIcon,
} from "../components/Icons.tsx";
import { Modal } from "../components/Modal.tsx";
import { PaletteSwatches } from "../components/PaletteSwatches.tsx";
import { EmojiPickerLoader } from "../components/ReactionBar.tsx";
import { RoleDot } from "../components/RoleDot.tsx";
import {
  NO_SERVER_EMOJI,
  ServerEmojiContext,
} from "../components/serverEmojiContext.ts";
import { StyledName } from "../components/StyledName.tsx";
import { confirmAction } from "../components/confirm.ts";
import { Button } from "../components/ui/Button.tsx";
import { Checkbox } from "../components/ui/Checkbox.tsx";
import { ChipGroup } from "../components/ui/ChipGroup.tsx";
import { nextChipIndex } from "../components/ui/chipKeys.ts";
import { IconButton } from "../components/ui/IconButton.tsx";
import { InlineStatus } from "../components/ui/InlineStatus.tsx";
import { Input } from "../components/ui/Input.tsx";
import { Popover } from "../components/ui/Popover.tsx";
import { Switch } from "../components/ui/Switch.tsx";
import {
  useInlineStatus,
  type InlineStatusValue,
} from "../components/ui/useInlineStatus.ts";
import { MEMBER_PERMISSIONS, PERMISSIONS } from "../servers/permissions.ts";
import {
  isPendingId,
  readServer,
  useCreateRole,
  useDeleteRole,
  useDuplicateRole,
  useReorderRoles,
  useSetRoleMembers,
  useUpdateRole,
  useUpdateServer,
} from "../servers/queries.ts";
import { roleReach } from "../servers/preview.ts";
import { ROLE_DESCRIPTION_MAX, ROLE_NAME_MAX } from "../servers/rules.ts";
import {
  BASE_ROLE,
  OWNER_ROLE,
  ROLE_COLORS,
  ROLE_FILTER_FROM,
  ROLE_MEMBERS_MAX,
  ROLES_MAX,
  actorIn,
  addLock,
  canMove,
  defaultRoleSelection,
  deleteLock,
  duplicateLock,
  duplicateRoleName,
  flagsOf,
  inheritedFromBase,
  matchesQuery,
  moveRole,
  newRoleInput,
  outranksRole,
  ownManageOff,
  lookBefore,
  paletteColor,
  PALETTE_COLORS,
  recolored,
  removeLock,
  roleCandidates,
  roleCounts,
  roleDescriptionEdit,
  roleHolders,
  roleRename,
  rolesInOrder,
  sightLosses,
  switchLock,
  sameLook,
  secondColor,
  syncRoleName,
  toggleId,
  togglePermission,
  voiceLosses,
  type LookPatch,
  type MoveDirection,
  type RoleLock,
  type RoleNameField,
} from "../servers/roles.ts";
import type {
  Channel,
  Member,
  Permission,
  RoleColor,
  ServerDetail,
  ServerRole,
} from "../servers/types.ts";
import { useVoiceRoster } from "../voice/roster.ts";
import "./serverRoles.css";
import { memberPicture } from "../people/displayName.ts";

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
 * switches Administrator on (GEL-319), cuts people from voice, hides the
 * channels (GEL-103) or turns off a `manage_server` the actor holds. The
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

  const ask = (
    permission: Permission,
    on: boolean,
  ): Promise<boolean> | true => {
    // Switching Administrator on hands out everything (GEL-319).
    if (on)
      return permission === "administrator"
        ? confirmAction({
            title: t("roles.adminTitle", { name: roleName }),
            message: t("roles.adminMessage"),
            confirmLabel: t("roles.adminConfirm"),
          })
        : true;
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
    // Switching off "Kanäle sehen" hides every channel (GEL-103): on "Alle
    // Mitglieder" from new members too, so that always asks.
    const blinded = sightLosses(now, target, permission);
    if (permission === "view_channels" && (target === BASE_ROLE || blinded > 0))
      return confirmAction({
        title: t("roles.channelsOffTitle"),
        message:
          target === BASE_ROLE
            ? t("roles.channelsOffBase")
            : t("roles.channelsOffMessage", { count: blinded }),
        confirmLabel: t("roles.channelsOffConfirm"),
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
    if (!(await ask(permission, on))) return;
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

/** The two tabs of a custom role's panel. */
type PanelTab = "settings" | "members";

/**
 * The list of roles (Inhaber, the custom roles, Alle Mitglieder) and the
 * panel of the chosen one. `initial` picks the first panel; by default the
 * first custom role, else Alle Mitglieder.
 */
export function RolesEditor({
  server,
  initial,
  onViewAs,
}: {
  server: ServerDetail;
  initial?: string;
  /** "Als diese Rolle ansehen" (GEL-110): starts a preview of the server as
   * a member with these roles; absent, the button is not offered. */
  onViewAs?: (roles: string[]) => void;
}) {
  const t = useT(serverSettings);
  const tr = useT(rolesCatalog);
  const client = useQueryClient();
  const userId = useUserId();
  const create = useCreateRole(server.id);
  const duplicate = useDuplicateRole(server.id);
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
  // Kept from role to role, to look through who holds which.
  const [tab, setTab] = useState<PanelTab>("settings");
  const [query, setQuery] = useState("");
  const custom = rolesInOrder(server);
  const filterable = custom.length >= ROLE_FILTER_FROM;
  const filter = filterable ? query.trim() : "";
  const shown = filter
    ? custom.filter((r) => matchesQuery(r.name, filter))
    : custom;
  const full = custom.length >= ROLES_MAX;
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
  // counts line up. A filter leaves gaps in the order shown: no moving.
  const arrows = !filter && custom.some(movable);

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
      setTab("settings");
      setFocusName(role.id);
    } catch {
      // The hook shows the toast and drops the row.
    }
  };

  /** Copies the role and opens the copy, its name ready to change. */
  const duplicateRole = async (source: ServerRole) => {
    status.clear();
    try {
      const copy = await duplicate.mutateAsync({
        id: source.id,
        name: duplicateRoleName(server, source.name, (name) =>
          t("roles.duplicateName", { name }),
        ),
      });
      setChosen(copy.id);
      setTab("settings");
      setFocusName(copy.id);
    } catch {
      // The hook shows the toast.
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
        {filterable ? (
          <Input
            type="search"
            className="roles-editor__filter"
            placeholder={t("roles.filter")}
            aria-label={t("roles.filter")}
            value={query}
            onChange={(event) => setQuery(event.target.value)}
          />
        ) : null}
        <ul ref={list} className="roles-editor__list">
          {row(OWNER_ROLE, "owner", tr("owner"), counts.owner, true)}
          {shown.map((r) =>
            row(
              r.id,
              r.color,
              r.name,
              counts.roles[r.id] ?? 0,
              !outranksRole(actor, r, server),
              moveButtons(r),
            ),
          )}
          {filter && shown.length === 0 ? (
            <li className="roles-editor__no-match">
              {t("roles.noMatch", { query: filter })}
            </li>
          ) : null}
          {row(BASE_ROLE, "base", tr("base"), counts.base)}
        </ul>
        <p className="roles-editor__order-hint">{t("roles.orderHint")}</p>
        <Button
          className="roles-editor__new"
          icon={<PlusIcon size={16} />}
          disabled={create.isPending || full}
          onClick={() => void addRole()}
        >
          {t("roles.new")}
        </Button>
        {full ? (
          <p className="roles-editor__order-hint">
            {t("roles.full", { max: ROLES_MAX })}
          </p>
        ) : null}
      </div>
      <div className="roles-editor__panel">
        {role ? (
          <CustomRolePanel
            key={role.id}
            server={server}
            role={role}
            status={status}
            focusName={focusName === role.id}
            tab={tab}
            onTab={setTab}
            duplicating={duplicate.isPending}
            onDuplicate={full ? null : () => void duplicateRole(role)}
            onViewAs={onViewAs && (() => onViewAs([role.id]))}
          />
        ) : selected === OWNER_ROLE ? (
          <OwnerPanel />
        ) : (
          <BasePanel
            server={server}
            status={status}
            onViewAs={onViewAs && (() => onViewAs([]))}
          />
        )}
        <InlineStatus status={status.status} />
      </div>
    </div>
  );
}

/** The switches of `flags` (by default all ten), in canonical order. */
function PermissionSwitches({
  flags = PERMISSIONS,
  checked,
  granted,
  lock,
  note: groupNote,
  disabled,
  onToggle,
}: {
  flags?: ReadonlyArray<(typeof PERMISSIONS)[number]>;
  checked: (permission: Permission) => boolean;
  /** For a flag shown on and fixed, the note why ("über „Alle
   * Mitglieder“", "in „Administrator“ enthalten"); else `null`. */
  granted?: (permission: Permission) => string | null;
  /** Why the actor may not flip this switch: it is disabled with the note. */
  lock?: (permission: Permission) => RoleLock | null;
  /** Said once above the switches. */
  note?: string | undefined;
  disabled?: boolean;
  onToggle?: (permission: Permission) => void;
}) {
  const t = useT(serverSettings);
  const titleId = useId();
  return (
    <div className="roles-editor__group" role="group" aria-labelledby={titleId}>
      <h4 id={titleId} className="roles-editor__label">
        {t("roles.permissionsLabel")}
      </h4>
      {groupNote ? <p className="roles-editor__note">{groupNote}</p> : null}
      <div className="roles-editor__permissions">
        {flags.map((permission) => {
          const via = granted?.(permission.id) ?? null;
          const fixed = via !== null;
          const locked = fixed || disabled ? null : lock?.(permission.id);
          // The group's note says that one for all of them.
          const note =
            via ??
            (locked && locked !== "selfAssignableLock"
              ? t(`roles.${locked}`)
              : null);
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
  onViewAs,
}: {
  server: ServerDetail;
  status: Status;
  onViewAs: (() => void) | undefined;
}) {
  const t = useT(serverSettings);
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
      <PanelHeader
        title={tr("base")}
        action={
          onViewAs ? (
            <Button size="sm" onClick={onViewAs}>
              {t("roles.viewAs")}
            </Button>
          ) : undefined
        }
      />
      <PermissionSwitches
        flags={MEMBER_PERMISSIONS}
        checked={(permission) => current.has(permission)}
        lock={(permission) =>
          switchLock(actorIn(server, userId), server, BASE_ROLE, permission)
        }
        onToggle={toggle}
      />
      <RoleReachLists server={server} role={BASE_ROLE} name={tr("base")} />
    </>
  );
}

function CustomRolePanel({
  server,
  role,
  status,
  focusName,
  tab,
  onTab,
  duplicating,
  onDuplicate,
  onViewAs,
}: {
  server: ServerDetail;
  role: ServerRole;
  status: Status;
  focusName: boolean;
  tab: PanelTab;
  onTab: (tab: PanelTab) => void;
  duplicating: boolean;
  /** `null` while the server has the most roles it may. */
  onDuplicate: (() => void) | null;
  onViewAs: (() => void) | undefined;
}) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const tr = useT(rolesCatalog);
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
  const described = role.description ?? "";
  const [description, setDescription] = useState<RoleNameField>({
    text: described,
    synced: described,
  });
  if (description.synced !== described && !errors.fields.description)
    setDescription(syncRoleName(description, described));
  const nameField = useRef<HTMLInputElement>(null);
  const colorId = useId();
  const tabsId = useId();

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

  /** Saves a change of the role's look (GEL-82): its colours or icon. An
   * undo puts the look back as it was and offers no undo of its own. */
  const restyle = (patch: LookPatch, undo = false) => {
    const before = latest();
    if (sameLook(before, patch)) return;
    status.clear();
    update.mutate(
      { id: role.id, patch },
      {
        onSuccess: () =>
          status.show(
            savedLine(
              tc("saved"),
              undo
                ? undefined
                : {
                    label: t("roles.undo"),
                    onClick: () => restyle(lookBefore(before, patch), true),
                  },
            ),
          ),
        onError: saved.onError,
      },
    );
  };
  const [pickingIcon, setPickingIcon] = useState(false);
  const shown = paletteColor(role.color);
  const color2 = paletteColor(role.color2);

  const describe = () => {
    const edit = roleDescriptionEdit(latest(), description.text);
    if (!edit) return;
    if ("code" in edit) {
      setFields({ description: fieldMessage("description", edit.code) });
      return;
    }
    status.clear();
    update.mutate({ id: role.id, patch: edit }, saved);
  };

  /** Turns a switch of the role over: shown apart in the member list
   * (GEL-321), mentionable by anyone (GEL-107), for members to choose
   * (GEL-163). An undo offers no undo of its own. */
  const flip = (
    flag: "hoist" | "mentionable" | "self_assignable",
    value = !latest()[flag],
    undo = false,
  ) => {
    status.clear();
    update.mutate(
      { id: role.id, patch: { [flag]: value } },
      {
        onSuccess: () =>
          status.show(
            savedLine(
              tc("saved"),
              undo
                ? undefined
                : {
                    label: t("roles.undo"),
                    onClick: () => flip(flag, !value, true),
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
  const admin = owned.has("administrator");
  const actor = actorIn(server, userId);
  const locked = !outranksRole(actor, role, server);
  const deleteBlocked = deleteLock(actor, role, server);
  const copyBlocked = duplicateLock(actor, role, server);
  const tabs: { id: PanelTab; label: string }[] = [
    { id: "settings", label: t("roles.tabSettings") },
    {
      id: "members",
      label: t("roles.tabMembers", {
        count: roleHolders(role, server).length,
      }),
    },
  ];
  return (
    <>
      <PanelHeader
        title={role.name}
        action={
          <div className="roles-editor__actions">
            {onViewAs ? (
              <Button size="sm" onClick={onViewAs}>
                {t("roles.viewAs")}
              </Button>
            ) : null}
            <Button
              size="sm"
              disabled={Boolean(copyBlocked) || !onDuplicate || duplicating}
              onClick={() => onDuplicate?.()}
            >
              {t("roles.duplicate")}
            </Button>
            <Button
              size="sm"
              variant="danger-outline"
              disabled={Boolean(deleteBlocked)}
              onClick={() => void deleteRole()}
            >
              {t("roles.delete")}
            </Button>
          </div>
        }
      />
      {locked ? (
        <p className="roles-editor__note">
          <LockIcon size={14} />
          {t("roles.lockedRank")}
        </p>
      ) : deleteBlocked ? (
        <p className="roles-editor__note">{t(`roles.${deleteBlocked}`)}</p>
      ) : copyBlocked === "notHeld" ? (
        <p className="roles-editor__note">{t("roles.duplicateNotHeld")}</p>
      ) : copyBlocked === "ownerOnly" ? (
        <p className="roles-editor__note">{t("roles.duplicateOwnerOnly")}</p>
      ) : null}
      <div
        role="tablist"
        aria-label={t("roles.tabsLabel", { name: role.name })}
        className="roles-editor__tabs"
      >
        {tabs.map((item, index) => (
          <button
            key={item.id}
            type="button"
            role="tab"
            id={`${tabsId}-${item.id}`}
            aria-controls={`${tabsId}-panel`}
            aria-selected={tab === item.id}
            tabIndex={tab === item.id ? 0 : -1}
            className="roles-editor__tab"
            onClick={() => onTab(item.id)}
            onKeyDown={(event) => {
              const next = nextChipIndex(
                event.key,
                index,
                tabs.map(() => false),
              );
              if (next === null) return;
              event.preventDefault();
              onTab(tabs[next]!.id);
              const sibling = event.currentTarget.parentElement?.children[next];
              if (sibling instanceof HTMLElement) sibling.focus();
            }}
          >
            {item.label}
          </button>
        ))}
      </div>
      <div
        role="tabpanel"
        id={`${tabsId}-panel`}
        aria-labelledby={`${tabsId}-${tab}`}
        className="roles-editor__tabpanel"
      >
        {tab === "members" ? (
          <RoleMembers server={server} role={role} />
        ) : (
          <>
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
            <div className="roles-editor__group">
              <h4 id={colorId} className="roles-editor__label">
                {t("roles.colorLabel")}
              </h4>
              <p className="roles-editor__preview" aria-hidden="true">
                <StyledName
                  style={{
                    font: null,
                    paint: shown
                      ? { kind: "role", color: shown, color2 }
                      : { kind: "plain" },
                    icon: role.icon
                      ? { emoji: role.icon, role: role.name }
                      : null,
                  }}
                >
                  {role.name}
                </StyledName>
              </p>
              <PaletteSwatches
                name={`role-color-${role.id}`}
                labelledBy={colorId}
                colors={ROLE_COLORS}
                checked={role.color}
                label={(color) => t(`roles.colorName.${color}`)}
                disabled={locked}
                onPick={(color) => restyle(recolored(latest(), color))}
              />
              {shown ? (
                <>
                  <ChipGroup
                    label={t("roles.colorMode")}
                    className="roles-editor__color-mode"
                    options={[
                      {
                        value: "solid",
                        label: t("roles.colorMode.solid"),
                        disabled: locked,
                      },
                      {
                        value: "gradient",
                        label: t("roles.colorMode.gradient"),
                        disabled: locked,
                      },
                    ]}
                    value={color2 ? "gradient" : "solid"}
                    onChange={(mode) =>
                      restyle({
                        color2: mode === "gradient" ? secondColor(shown) : "",
                      })
                    }
                  />
                  {color2 ? (
                    <div className="roles-editor__color2">
                      <h5 id={`${colorId}-2`} className="roles-editor__label">
                        {t("roles.color2Label")}
                      </h5>
                      <PaletteSwatches
                        name={`role-color2-${role.id}`}
                        labelledBy={`${colorId}-2`}
                        colors={PALETTE_COLORS.filter((c) => c !== shown)}
                        checked={color2}
                        label={(color) => t(`roles.colorName.${color}`)}
                        disabled={locked}
                        onPick={(color) => restyle({ color2: color })}
                      />
                    </div>
                  ) : null}
                </>
              ) : null}
            </div>
            <div className="roles-editor__group roles-editor__icon">
              <h4 className="roles-editor__label">{t("roles.iconLabel")}</h4>
              <div className="roles-editor__icon-row">
                {role.icon ? (
                  <span
                    className="roles-editor__icon-shown"
                    role="img"
                    aria-label={role.name}
                  >
                    {role.icon}
                  </span>
                ) : null}
                <Button
                  size="sm"
                  disabled={locked}
                  onClick={() => setPickingIcon(true)}
                >
                  {t("roles.iconPick")}
                </Button>
                {role.icon ? (
                  <Button
                    size="sm"
                    variant="ghost"
                    disabled={locked}
                    onClick={() => restyle({ icon: "" })}
                  >
                    {t("roles.iconRemove")}
                  </Button>
                ) : null}
              </div>
              {/* Standard emoji only: a role's icon shows outside its
                  server too, on desktop and in the profile card. */}
              <Modal
                open={pickingIcon}
                onClose={() => setPickingIcon(false)}
                title={t("roles.iconLabel")}
                wide
              >
                {pickingIcon ? (
                  <ServerEmojiContext.Provider value={NO_SERVER_EMOJI}>
                    <EmojiPickerLoader
                      onSelect={(emoji) => {
                        setPickingIcon(false);
                        restyle({ icon: emoji });
                      }}
                    />
                  </ServerEmojiContext.Provider>
                ) : null}
              </Modal>
            </div>
            <div className="roles-editor__group">
              <label className="ui-choice-row ui-choice-row--between roles-hoist">
                <span className="ui-choice-text">
                  {t("roles.hoistLabel")}
                  <small>{t("roles.hoistHint")}</small>
                </span>
                <Switch
                  checked={role.hoist}
                  disabled={locked}
                  onChange={() => flip("hoist")}
                />
              </label>
              <label className="ui-choice-row ui-choice-row--between roles-mentionable">
                <span className="ui-choice-text">
                  {t("roles.mentionableLabel")}
                  <small>
                    {t("roles.mentionableHint", { role: role.name })}
                  </small>
                </span>
                <Switch
                  checked={role.mentionable}
                  disabled={locked}
                  onChange={() => flip("mentionable")}
                />
              </label>
              <label className="ui-choice-row ui-choice-row--between roles-self-assignable">
                <span className="ui-choice-text">
                  {t("roles.selfAssignableLabel")}
                  <small>{t("roles.selfAssignableHint")}</small>
                </span>
                {role.permissions.length > 0 ? (
                  <span className="roles-permission__note">
                    {t("roles.selfAssignableFlags")}
                  </span>
                ) : null}
                <Switch
                  checked={role.self_assignable ?? false}
                  disabled={locked || role.permissions.length > 0}
                  onChange={() => flip("self_assignable")}
                />
              </label>
              <form
                className="roles-editor__description"
                noValidate
                onSubmit={(event) => {
                  event.preventDefault();
                  describe();
                }}
              >
                <Field
                  id={`role-description-${role.id}`}
                  label={t("roles.descriptionLabel")}
                  type="text"
                  maxLength={ROLE_DESCRIPTION_MAX}
                  value={description.text}
                  disabled={locked}
                  onChange={(event) => {
                    const text = event.target.value;
                    setDescription((field) => ({ ...field, text }));
                    clearField("description");
                  }}
                  onBlur={describe}
                  error={errors.fields.description}
                  hint={t("roles.descriptionHint")}
                />
              </form>
            </div>
            <PermissionSwitches
              note={
                role.self_assignable && !locked
                  ? t("roles.selfAssignableLock")
                  : undefined
              }
              checked={(permission) => owned.has(permission)}
              granted={(permission) =>
                // The stored flags stay; Administrator only covers them.
                admin && permission !== "administrator"
                  ? t("roles.includedInAdmin")
                  : inheritedFromBase(server, permission)
                    ? t("roles.inherited", { role: tr("base") })
                    : null
              }
              lock={(permission) =>
                switchLock(actor, server, role.id, permission)
              }
              disabled={locked}
              onToggle={toggle}
            />
            <RoleReachLists server={server} role={role.id} name={role.name} />
          </>
        )}
      </div>
    </>
  );
}

type ReachList = "reachSees" | "reachUnlocks" | "reachWrites" | "reachSpeaks";

/**
 * Which channels a role opens (GEL-110), as its preview shows the server:
 * those it unlocks (for "Alle Mitglieder" those it sees), and for a custom
 * role the limited ones it may write or speak in.
 */
function RoleReachLists({
  server,
  role,
  name,
}: {
  server: ServerDetail;
  role: string;
  name: string;
}) {
  const t = useT(serverSettings);
  const reach = roleReach(server, role);
  const lists: { key: ReachList; channels: Channel[] }[] =
    role === BASE_ROLE
      ? [{ key: "reachSees", channels: reach.sees }]
      : [
          { key: "reachUnlocks", channels: reach.sees },
          { key: "reachWrites", channels: reach.writes },
          { key: "reachSpeaks", channels: reach.speaks },
        ];
  return (
    <section
      className="roles-editor__group roles-reach"
      aria-label={t("roles.reachLabel", { name })}
    >
      {lists.map(({ key, channels }) => (
        <div key={key} className="roles-reach__list">
          <h4 className="roles-editor__label">{t(`roles.${key}`)}</h4>
          {channels.length > 0 ? (
            <ul aria-label={t(`roles.${key}`)}>
              {channels.map((channel) => (
                <li key={channel.id}>
                  {channel.kind === "voice" ? (
                    <SpeakerIcon size={14} />
                  ) : (
                    <HashIcon size={14} />
                  )}
                  {channel.name}
                </li>
              ))}
            </ul>
          ) : (
            <p className="roles-editor__text">{t("roles.reachNone")}</p>
          )}
        </div>
      ))}
    </section>
  );
}

/**
 * The Mitglieder tab of a custom role: who holds it, each with a remove
 * button, and "Mitglieder hinzufügen", a checklist of the others that adds
 * the ones checked in one request. Locked as the rank rules say.
 */
function RoleMembers({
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
          {holders.map((member) => {
            const lock = removeLock(actor, role, member, server);
            return (
              <li key={member.user_id} className="role-members__row">
                <Avatar
                  id={member.user_id}
                  name={member.name}
                  url={memberPicture(member)}
                  decorative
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
            {candidates.map((member) => {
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
