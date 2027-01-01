// Server settings › Rollen (#516): the list of roles and the panel of the
// chosen one, with what it may do, how it looks, who holds it (GEL-88) and
// which channels it opens (GEL-110). Every change saves at once, optimistic
// like the permission switches before it.

import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { flushSync } from "react-dom";

import { useUserId } from "../auth/scope.ts";
import { ChannelIcon } from "../components/ChannelIcon.tsx";
import { confirmAction } from "../components/confirm.ts";
import { ChevronIcon, LockIcon, PlusIcon } from "../components/Icons.tsx";
import { MoreButton } from "../components/MoreButton.tsx";
import { RoleDot } from "../components/RoleDot.tsx";
import { Tabs } from "../components/ui/Tabs.tsx";
import { Button } from "../components/ui/Button.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { InlineStatus } from "../components/ui/InlineStatus.tsx";
import { Input } from "../components/ui/Input.tsx";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { roles as rolesCatalog } from "../i18n/catalogs/roles.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { matchesQuery } from "../people/nameSearch.ts";
import { MEMBER_PERMISSIONS, PERMISSIONS } from "../servers/permissions.ts";
import { roleReach } from "../servers/preview.ts";
import {
  isPendingId,
  readServer,
  useCreateRole,
  useDeleteRole,
  useDuplicateRole,
  useReorderRoles,
  useUpdateRole,
  useUpdateServer,
} from "../servers/queries.ts";
import {
  BASE_ROLE,
  OWNER_ROLE,
  ROLE_FILTER_FROM,
  ROLES_MAX,
  actorIn,
  canMove,
  defaultRoleSelection,
  deleteLock,
  duplicateLock,
  duplicateRoleName,
  moveRole,
  newRoleInput,
  outranksRole,
  roleCounts,
  roleHolders,
  rolesInOrder,
  switchLock,
  type MoveDirection,
} from "../servers/roles.ts";
import type {
  Channel,
  Permission,
  RoleColor,
  ServerDetail,
  ServerRole,
} from "../servers/types.ts";
import { RoleLook } from "./RoleLook.tsx";
import { RoleMembers } from "./RoleMembers.tsx";
import { PermissionSwitches, useFlagSwitch } from "./RolePermissions.tsx";
import type { Status } from "./roleStatus.ts";
import "./serverRoles.css";

/** The tabs of a role's panel. */
type PanelTab = "permissions" | "look" | "members" | "channels";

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
  const [tab, setTab] = useState<PanelTab>("permissions");
  const [query, setQuery] = useState("");
  // Where there is no room for both, the list or the role is shown.
  const [level, setLevel] = useState<"list" | "role">(
    initial ? "role" : "list",
  );
  const back = useRef<HTMLButtonElement>(null);
  const editor = useRef<HTMLDivElement>(null);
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
      setTab("look");
      setFocusName(role.id);
      setLevel("role");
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
      setTab("look");
      setFocusName(copy.id);
      setLevel("role");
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
          flushSync(() => {
            setChosen(id);
            setLevel("role");
          });
          editor.current?.closest(".settings-scroll")?.scrollTo({ top: 0 });
          // Shown only where the list gave way: the focus goes along.
          back.current?.focus({ preventScroll: true });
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
  const backButton = (
    <IconButton
      ref={back}
      size="sm"
      className="settings-back roles-editor__back"
      label={t("roles.back")}
      icon={<ChevronIcon size={18} />}
      onClick={() => {
        flushSync(() => setLevel("list"));
        list.current
          ?.querySelector<HTMLElement>('[aria-current="true"]')
          ?.focus();
      }}
    />
  );
  return (
    <div ref={editor} className="roles-editor" data-level={level}>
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
        <button
          type="button"
          className="roles-editor__row roles-editor__new"
          disabled={create.isPending || full}
          onClick={() => void addRole()}
        >
          <PlusIcon size={16} />
          {t("roles.new")}
        </button>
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
            back={backButton}
            duplicating={duplicate.isPending}
            onDuplicate={full ? null : () => void duplicateRole(role)}
            onViewAs={onViewAs && (() => onViewAs([role.id]))}
          />
        ) : selected === OWNER_ROLE ? (
          <OwnerPanel back={backButton} />
        ) : (
          <BasePanel
            server={server}
            status={status}
            tab={tab}
            onTab={setTab}
            back={backButton}
            onViewAs={onViewAs && (() => onViewAs([]))}
          />
        )}
      </div>
    </div>
  );
}

/** The panel's head, which stays while its page scrolls: the role, what to
 * do with it, its tabs and how the last change went. */
function Panel({
  dot,
  name,
  back,
  actions,
  tabs,
  tab,
  onTab,
  status,
  children,
}: {
  dot: RoleColor | "owner" | "base";
  name: string;
  /** To the list, where it gave way to this panel. */
  back: ReactNode;
  actions?: ReactNode;
  tabs: readonly { id: PanelTab; label: string }[];
  tab?: PanelTab;
  onTab?: (tab: PanelTab) => void;
  status?: Status;
  children: ReactNode;
}) {
  const t = useT(serverSettings);
  const id = useId();
  return (
    <>
      <div className="roles-editor__head">
        <div className="roles-editor__header">
          {back}
          <RoleDot color={dot} />
          <h2>{name}</h2>
          {actions}
        </div>
        {tabs.length > 0 ? (
          <div className="roles-editor__tabbar">
            {tab && onTab ? (
              <Tabs
                id={id}
                label={t("roles.tabsLabel", { name })}
                tabs={tabs}
                value={tab}
                onChange={onTab}
              />
            ) : null}
            {status ? <InlineStatus status={status.status} /> : null}
          </div>
        ) : null}
      </div>
      {tabs.length > 0 ? (
        <div
          role="tabpanel"
          id={`${id}-panel`}
          aria-labelledby={`${id}-${tab}`}
          className="roles-editor__tabpanel"
        >
          {children}
        </div>
      ) : (
        children
      )}
    </>
  );
}

function ViewAs({ onClick }: { onClick: () => void }) {
  const t = useT(serverSettings);
  return (
    <Button size="sm" onClick={onClick}>
      {t("roles.viewAs")}
    </Button>
  );
}

function OwnerPanel({ back }: { back: ReactNode }) {
  const t = useT(serverSettings);
  const tr = useT(rolesCatalog);
  return (
    <Panel dot="owner" name={tr("owner")} back={back} tabs={[]}>
      <p className="roles-editor__text">{t("roles.ownerText")}</p>
    </Panel>
  );
}

/** "Alle Mitglieder" is `member_permissions`: fixed name, no colour. */
function BasePanel({
  server,
  status,
  tab: picked,
  onTab,
  back,
  onViewAs,
}: {
  server: ServerDetail;
  status: Status;
  tab: PanelTab;
  onTab: (tab: PanelTab) => void;
  back: ReactNode;
  onViewAs: (() => void) | undefined;
}) {
  const t = useT(serverSettings);
  const tr = useT(rolesCatalog);
  const userId = useUserId();
  const update = useUpdateServer(server.id);
  const name = tr("base");
  const tab = picked === "channels" ? "channels" : "permissions";
  const toggle = useFlagSwitch(
    server,
    BASE_ROLE,
    name,
    status,
    (member_permissions, done) => update.mutate({ member_permissions }, done),
  );
  return (
    <Panel
      dot="base"
      name={name}
      back={back}
      actions={onViewAs ? <ViewAs onClick={onViewAs} /> : null}
      tabs={[
        { id: "permissions", label: t("roles.tabPermissions") },
        { id: "channels", label: t("roles.tabChannels") },
      ]}
      tab={tab}
      onTab={onTab}
      status={status}
    >
      {tab === "channels" ? (
        <RoleReachLists server={server} role={BASE_ROLE} name={name} />
      ) : (
        <PermissionSwitches
          permissions={MEMBER_PERMISSIONS}
          held={new Set<Permission>(server.member_permissions)}
          lock={(permission) =>
            switchLock(actorIn(server, userId), server, BASE_ROLE, permission)
          }
          onToggle={toggle}
        />
      )}
    </Panel>
  );
}

function CustomRolePanel({
  server,
  role,
  status,
  focusName,
  tab,
  onTab,
  back,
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
  back: ReactNode;
  duplicating: boolean;
  /** `null` while the server has the most roles it may. */
  onDuplicate: (() => void) | null;
  onViewAs: (() => void) | undefined;
}) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const tr = useT(rolesCatalog);
  const userId = useUserId();
  const update = useUpdateRole(server.id);
  const remove = useDeleteRole(server.id);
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
  const actor = actorIn(server, userId);
  const locked = !outranksRole(actor, role, server);
  const deleteBlocked = deleteLock(actor, role, server);
  const copyBlocked = duplicateLock(actor, role, server);
  return (
    <Panel
      dot={role.color}
      name={role.name}
      back={back}
      actions={
        <>
          {onViewAs ? <ViewAs onClick={onViewAs} /> : null}
          <MoreButton
            label={t("moreFor", { name: role.name })}
            entries={[
              {
                kind: "item",
                label: t("roles.duplicate"),
                icon: "copy",
                hint:
                  copyBlocked === "notHeld"
                    ? t("roles.duplicateNotHeld")
                    : copyBlocked === "ownerOnly"
                      ? t("roles.duplicateOwnerOnly")
                      : undefined,
                disabled: Boolean(copyBlocked) || !onDuplicate || duplicating,
                onSelect: () => onDuplicate?.(),
              },
              {
                kind: "item",
                label: t("roles.delete"),
                icon: "trash",
                hint: deleteBlocked ? t(`roles.${deleteBlocked}`) : undefined,
                disabled: Boolean(deleteBlocked),
                onSelect: () => void deleteRole(),
              },
            ]}
          />
        </>
      }
      tabs={[
        { id: "permissions", label: t("roles.tabPermissions") },
        { id: "look", label: t("roles.tabLook") },
        {
          id: "members",
          label: t("roles.tabMembers", {
            count: roleHolders(role, server).length,
          }),
        },
        { id: "channels", label: t("roles.tabChannels") },
      ]}
      tab={tab}
      onTab={onTab}
      status={status}
    >
      {locked ? (
        <p className="roles-editor__note">
          <LockIcon size={14} />
          {t("roles.lockedRank")}
        </p>
      ) : null}
      {tab === "look" ? (
        <RoleLook
          server={server}
          role={role}
          status={status}
          locked={locked}
          focusName={focusName}
        />
      ) : tab === "members" ? (
        <RoleMembers server={server} role={role} />
      ) : tab === "channels" ? (
        <RoleReachLists server={server} role={role.id} name={role.name} />
      ) : (
        <PermissionSwitches
          permissions={PERMISSIONS}
          held={new Set<Permission>(role.permissions)}
          base={{ name: tr("base"), permissions: server.member_permissions }}
          note={
            role.self_assignable && !locked
              ? t("roles.selfAssignableLock")
              : undefined
          }
          lock={(permission) => switchLock(actor, server, role.id, permission)}
          disabled={locked}
          onToggle={toggle}
        />
      )}
    </Panel>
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
                  <ChannelIcon kind={channel.kind} size={14} />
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
