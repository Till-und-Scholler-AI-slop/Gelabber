// Server settings › Rollen › Rechte: what a role adds, and its switches in
// groups. What "Alle Mitglieder" gives already is one line of each group.

import { useQueryClient } from "@tanstack/react-query";
import { useId, type ReactNode } from "react";

import { useUserId } from "../auth/scope.ts";
import { confirmAction } from "../components/confirm.ts";
import { SettingsGroup, SwitchRow } from "../components/SettingsRows.tsx";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { PERMISSIONS } from "../servers/permissions.ts";
import { readServer } from "../servers/queries.ts";
import {
  BASE_ROLE,
  actorIn,
  flagsOf,
  ownManageOff,
  sightLosses,
  switchLock,
  togglePermission,
  voiceLosses,
  type RoleLock,
} from "../servers/roles.ts";
import type { Permission, ServerDetail } from "../servers/types.ts";
import { useVoiceRoster } from "../voice/roster.ts";
import { savedLine, type Status } from "./roleStatus.ts";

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
export function useFlagSwitch(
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

/** The switches' groups; every permission is in one. */
export const PERMISSION_GROUPS = [
  {
    id: "text",
    permissions: [
      "view_channels",
      "read_history",
      "send_messages",
      "send_files",
      "add_reactions",
      "embed_links",
    ],
  },
  {
    id: "voice",
    permissions: ["join_voice", "speak", "voice_activity", "camera", "go_live"],
  },
  {
    id: "moderation",
    permissions: [
      "moderate_members",
      "manage_messages",
      "pin_messages",
      "mention_everyone",
      "create_invites",
    ],
  },
  {
    id: "management",
    permissions: ["manage_channels", "manage_server", "administrator"],
  },
] as const satisfies readonly {
  id: string;
  permissions: readonly Permission[];
}[];

const keyOf = (permission: Permission) =>
  PERMISSIONS.find(({ id }) => id === permission)!.key;

/** The switches of one role, or of "Alle Mitglieder". */
export function PermissionSwitches({
  permissions,
  held,
  base,
  lock,
  note,
  disabled = false,
  onToggle,
}: {
  /** The flags this role can have at all. */
  permissions: ReadonlyArray<(typeof PERMISSIONS)[number]>;
  held: ReadonlySet<Permission>;
  /** What every member may already, and that role's name; not for "Alle
   * Mitglieder" itself. */
  base?: { name: string; permissions: readonly Permission[] };
  /** Why the actor may not flip this switch. */
  lock: (permission: Permission) => RoleLock | null;
  /** Said once above the switches. */
  note?: string | undefined;
  disabled?: boolean;
  onToggle: (permission: Permission) => void;
}) {
  const t = useT(serverSettings);
  const ids = useId();
  // The stored flags stay; Administrator only covers them.
  const admin = held.has("administrator");
  const inherited = (permission: Permission) =>
    !admin && Boolean(base?.permissions.includes(permission));
  const label = (permission: Permission) =>
    t(`permission.${keyOf(permission)}.label`);
  const adds = PERMISSION_GROUPS.flatMap(({ permissions }) =>
    permissions.filter(
      (permission) =>
        held.has(permission) &&
        !inherited(permission) &&
        (!admin || permission === "administrator"),
    ),
  );
  const switchId = (permission: Permission) => `${ids}-${permission}`;
  return (
    <div className="role-permissions">
      {base ? (
        <p className="role-permissions__adds">
          {adds.length === 0 ? (
            t("roles.addsNothing")
          ) : (
            <>
              {t("roles.adds")}{" "}
              {adds.map((permission, index) => (
                <span key={permission}>
                  <button
                    type="button"
                    onClick={() => {
                      const control = document.getElementById(
                        switchId(permission),
                      );
                      control?.scrollIntoView({ block: "center" });
                      control?.focus({ preventScroll: true });
                    }}
                  >
                    {label(permission)}
                  </button>
                  {index < adds.length - 1 ? ", " : ""}
                </span>
              ))}
            </>
          )}
        </p>
      ) : null}
      {note ? <p className="setting-hint">{note}</p> : null}
      {PERMISSION_GROUPS.map((group) => {
        const own = group.permissions.filter(
          (permission) =>
            permissions.some(({ id }) => id === permission) &&
            (!admin || permission === "administrator"),
        );
        if (own.length === 0) return null;
        const given = own.filter(inherited);
        return (
          <SettingsGroup
            key={group.id}
            title={t(`permission.group.${group.id}`)}
          >
            {own
              .filter((permission) => !inherited(permission))
              .map((permission) => {
                // Deleting messages includes pinning them (GEL-116).
                const included =
                  permission === "pin_messages" && held.has("manage_messages");
                const locked = disabled ? null : lock(permission);
                let hint: ReactNode = null;
                if (included) hint = t("roles.includedInDelete");
                // The group's note says that one for all of them.
                else if (locked && locked !== "selfAssignableLock")
                  hint = t(`roles.${locked}`);
                return (
                  <div
                    key={permission}
                    className={
                      permission === "pin_messages"
                        ? "role-permissions__row is-part"
                        : "role-permissions__row"
                    }
                    title={t(`permission.${keyOf(permission)}.hint`)}
                  >
                    <SwitchRow
                      id={switchId(permission)}
                      label={label(permission)}
                      hint={hint}
                      checked={included || held.has(permission)}
                      disabled={disabled || included || locked !== null}
                      onChange={() => onToggle(permission)}
                    />
                  </div>
                );
              })}
            {given.length > 0 && base ? (
              <p className="setting-hint">
                {t("roles.fromRole", {
                  role: base.name,
                  permissions: given.map(label).join(", "),
                })}
              </p>
            ) : null}
          </SettingsGroup>
        );
      })}
    </div>
  );
}
