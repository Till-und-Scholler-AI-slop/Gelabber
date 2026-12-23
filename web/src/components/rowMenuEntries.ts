// What a navigation row's menu (RowMenu.tsx) offers, as data: the native
// app lists the same entries (desktop/ui/src/screens/shell/row_menu.rs).
import type { NotifyLevel } from "../messages/notifyLevel.ts";
import type { UndoRead } from "../messages/readState.ts";
import {
  LEVELS,
  MUTES,
  inheritLabel,
  levelHint,
  mutedLine,
  type Inherited,
  type MutedAbove,
  type Snapshot,
} from "./notificationActions.ts";
import type { NotificationTarget } from "./notificationTarget.ts";
import { translate } from "../i18n/catalog.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { can } from "../servers/permissions.ts";
import { ROLE_COLORS, paletteColor } from "../servers/roles.ts";
import type { PaletteColor, RoleColor, Server } from "../servers/types.ts";

export type MenuIcon =
  | "check-check"
  | "bell"
  | "bell-off"
  | "gear"
  | "pencil"
  | "copy"
  | "phone"
  | "plus"
  | "trash"
  | "link"
  | "smile"
  | "eye"
  | "users"
  | "arrow-right"
  | "arrow-up"
  | "arrow-down"
  | "pin"
  | "folder"
  | "lock"
  | "tag"
  | "close";

export type LeafEntry =
  | {
      kind: "item";
      label: string;
      icon?: MenuIcon;
      /** A second line, e.g. how long a mute still holds. */
      hint?: string;
      /** Muted, at the end of the line, e.g. the time it stands for. */
      detail?: string;
      danger?: boolean;
      /** Shown dimmed and does nothing, e.g. marking read with nothing
       * unread. */
      disabled?: boolean;
      /** What choosing it does, at the end of the line, e.g. "Entfernen"
       * beside a name. */
      action?: string;
      onSelect: () => void;
    }
  | {
      kind: "radio";
      label: string;
      checked: boolean;
      /** The colour it stands for, as a dot before the label. */
      swatch?: RoleColor;
      onSelect: () => void;
    }
  | { kind: "separator" };

/** An entry of a menu; a submenu holds entries without submenus. */
export type MenuEntry =
  | LeafEntry
  | {
      kind: "submenu";
      label: string;
      icon?: MenuIcon;
      /** A second line, e.g. the level chosen in it. */
      hint?: string;
      entries: LeafEntry[];
    };

/** The part of `useNotificationActions` the entries call. */
export type NotificationMenuActions = {
  muted: boolean;
  /** Whether anything is unread to mark read. */
  unread: boolean;
  own: Snapshot;
  inherited: Inherited;
  isLevel: (level: NotifyLevel | null) => boolean;
  /** Resolves to its "Rückgängig". */
  markRead: () => Promise<UndoRead>;
  mute: (minutes?: number) => Promise<unknown>;
  unmute: () => Promise<unknown>;
  setLevel: (level: NotifyLevel | null) => Promise<unknown>;
  /** Saves a setting as it was before a change. */
  restore: (snapshot: Snapshot) => Promise<unknown>;
  /** The server, or a channel's category, whose mute silences the target
   * too. */
  mutedAbove: MutedAbove | null;
  unmuteAbove: () => Promise<unknown>;
  restoreAbove: (above: MutedAbove) => Promise<unknown>;
  openSettings: () => void;
};

/**
 * The notification entries of a server, category, channel or conversation:
 * mark it read, mute it (or end the mute, or that of the server or category
 * it is in), its level, and the dialog with all of it. All direct messages together can
 * only be marked read; marking read waits for something unread. `failed`
 * reports a save that did not go through, naming what did not happen.
 */
export function notificationEntries(
  target: NotificationTarget,
  actions: NotificationMenuActions,
  failed: (what: string) => (error: unknown) => void,
): MenuEntry[] {
  const saving = (promise: Promise<unknown>) =>
    void promise.catch(failed(translate(shell, "rowMenu.notSaved")));
  const entries: MenuEntry[] = [
    {
      kind: "item",
      label: translate(
        shell,
        target.allDms ? "rowMenu.markAllDmsRead" : "rowMenu.markRead",
      ),
      icon: "check-check",
      disabled: !actions.unread,
      onSelect: () =>
        void actions
          .markRead()
          .catch(failed(translate(shell, "rowMenu.notMarkedRead"))),
    },
  ];
  if (target.allDms) return entries;
  if (target.voiceChat) {
    entries.push(voiceChatNotifications(target, actions, saving));
    return entries;
  }
  entries.push(
    actions.muted
      ? {
          kind: "item",
          label: translate(shell, "rowMenu.unmute"),
          hint: mutedLine(actions.own.muted_until),
          // Where "Stummschalten" was, with its icon: the levels keep the
          // bell.
          icon: "bell-off",
          onSelect: () => saving(actions.unmute()),
        }
      : actions.mutedAbove
        ? // Muting this too would change nothing you notice.
          {
            kind: "item",
            label: translate(
              shell,
              actions.mutedAbove.scope === "server"
                ? "rowMenu.unmuteServer"
                : "rowMenu.unmuteCategory",
            ),
            hint: translate(shell, "rowMenu.mutedThrough", {
              name: actions.mutedAbove.name,
            }),
            icon: "bell-off",
            onSelect: () => saving(actions.unmuteAbove()),
          }
        : {
            kind: "submenu",
            label: translate(shell, "rowMenu.mute"),
            icon: "bell-off",
            entries: MUTES.map((mute) => ({
              kind: "item",
              label: mute.label,
              onSelect: () => saving(actions.mute(mute.minutes)),
            })),
          },
  );
  // A conversation has no level of its own: every message is for you.
  if (!target.dm)
    entries.push({
      kind: "submenu",
      label: translate(shell, "rowMenu.notifyAbout"),
      icon: "bell",
      hint: levelHint(target, actions.own.level, actions.inherited),
      entries: levelEntries(target, actions, saving),
    });
  entries.push({
    kind: "item",
    label: translate(shell, "rowMenu.notificationSettings"),
    icon: "gear",
    onSelect: actions.openSettings,
  });
  return entries;
}

/** The level choices: what is inherited ("Wie der Server (…)", a server's
 * default) where there is something, then each level. */
function levelEntries(
  target: NotificationTarget,
  actions: NotificationMenuActions,
  saving: (promise: Promise<unknown>) => void,
): LeafEntry[] {
  const inherit = inheritLabel(target, actions.inherited);
  return [
    ...(inherit
      ? [
          {
            kind: "radio" as const,
            label: inherit,
            checked: actions.isLevel(null),
            onSelect: () => saving(actions.setLevel(null)),
          },
        ]
      : []),
    ...LEVELS.map((row) => ({
      kind: "radio" as const,
      label: row.label,
      checked: actions.isLevel(row.level),
      onSelect: () => saving(actions.setLevel(row.level)),
    })),
  ];
}

/**
 * A voice channel's chat (GEL-211) in one submenu, "Chat-Benachrichtigungen"
 * (design review F22): its level, its mute and the dialog, so the row's
 * menu keeps "Beitreten" and the channel's own entries in sight. A submenu
 * holds no submenu: "Chat stummschalten" here holds until it is lifted,
 * and the dialog keeps the timed mutes. The entries name the chat: on a
 * voice channel "Stummschalten" would read as the microphone (F6).
 */
function voiceChatNotifications(
  target: NotificationTarget,
  actions: NotificationMenuActions,
  saving: (promise: Promise<unknown>) => void,
): MenuEntry {
  return {
    kind: "submenu",
    label: translate(shell, "rowMenu.chatNotifications"),
    icon: "bell",
    entries: [
      ...levelEntries(target, actions, saving),
      { kind: "separator" },
      actions.muted
        ? {
            kind: "item",
            label: translate(shell, "rowMenu.unmuteChat"),
            hint: mutedLine(actions.own.muted_until),
            icon: "bell-off",
            onSelect: () => saving(actions.unmute()),
          }
        : {
            kind: "item",
            label: translate(shell, "rowMenu.muteChat"),
            icon: "bell-off",
            onSelect: () => saving(actions.mute()),
          },
      { kind: "separator" },
      {
        kind: "item",
        label: translate(shell, "rowMenu.notificationSettings"),
        icon: "gear",
        onSelect: actions.openSettings,
      },
    ],
  };
}

/** The moves of an entry up and down its list (GEL-189, GEL-174), `null` at
 * that end. */
export type Moves = Record<"up" | "down", (() => void) | null>;

/** What a server does with the rail's folders (GEL-192). */
export type FolderChoices = {
  /** The folders it is not in. */
  others: { id: string; label: string }[];
  add: (folder: string) => void;
  /** Asks what the new folder holds. */
  create: () => void;
  /** Out of its folder, `null` in none. */
  remove: (() => void) | null;
};

/** What a server's own entries do on the rail; `null` where the server
 * keeps no arrangement. */
export type ServerRailActions = {
  moves: Moves;
  /** `null` with no other server to share a folder with. */
  folders: FolderChoices | null;
};

export type ServerMenuActions = {
  invite: () => void;
  leave: () => void;
  rail: ServerRailActions | null;
};

export function moveEntries({ up, down }: Moves): LeafEntry[] {
  return [
    {
      kind: "item",
      label: translate(shell, "serverMenu.moveUp"),
      icon: "arrow-up",
      disabled: up === null,
      onSelect: () => up?.(),
    },
    {
      kind: "item",
      label: translate(shell, "serverMenu.moveDown"),
      icon: "arrow-down",
      disabled: down === null,
      onSelect: () => down?.(),
    },
  ];
}

function folderChoices(choices: FolderChoices): MenuEntry[] {
  const { others, add, create, remove } = choices;
  const entries: MenuEntry[] = [
    {
      kind: "submenu",
      label: translate(shell, "railFolder.addTo"),
      icon: "folder",
      entries: [
        ...others.map(({ id, label }) => ({
          kind: "item" as const,
          label,
          onSelect: () => add(id),
        })),
        ...(others.length > 0 ? [{ kind: "separator" as const }] : []),
        {
          kind: "item",
          label: translate(shell, "railFolder.new"),
          icon: "plus",
          onSelect: create,
        },
      ],
    },
  ];
  if (remove)
    entries.push({
      kind: "item",
      label: translate(shell, "railFolder.remove"),
      icon: "close",
      onSelect: remove,
    });
  return entries;
}

export type FolderMenuActions = {
  moves: Moves;
  color: string | null;
  setColor: (color: PaletteColor | null) => void;
  rename: () => void;
  ungroup: () => void;
};

/** The menu of a folder on the rail. */
export function folderEntries(actions: FolderMenuActions): MenuEntry[] {
  const chosen = paletteColor(actions.color) ?? "none";
  return [
    ...moveEntries(actions.moves),
    { kind: "separator" },
    {
      kind: "item",
      label: translate(shell, "railFolder.rename"),
      icon: "pencil",
      onSelect: actions.rename,
    },
    {
      kind: "submenu",
      label: translate(shell, "railFolder.color"),
      icon: "folder",
      entries: ROLE_COLORS.map((color) => ({
        kind: "radio",
        label: translate(serverSettings, `roles.colorName.${color}`),
        swatch: color,
        checked: color === chosen,
        onSelect: () => actions.setColor(paletteColor(color)),
      })),
    },
    { kind: "separator" },
    {
      kind: "item",
      label: translate(shell, "railFolder.ungroup"),
      icon: "close",
      onSelect: actions.ungroup,
    },
  ];
}

/**
 * A server's own entries, after its notification entries: invite for those
 * who may, up and down the rail and into its folders, and for everyone but
 * the owner, leave, last and red. The owner cannot leave; they delete or hand over the server
 * in its settings.
 */
export function serverEntries(
  server: Pick<Server, "role" | "permissions">,
  actions: ServerMenuActions,
): MenuEntry[] {
  const entries: MenuEntry[] = [];
  if (can(server, "create_invites"))
    entries.push({
      kind: "item",
      label: translate(shell, "serverMenu.invite"),
      icon: "link",
      onSelect: actions.invite,
    });
  if (actions.rail) {
    const { moves, folders } = actions.rail;
    entries.push(
      ...moveEntries(moves),
      ...(folders ? folderChoices(folders) : []),
    );
  }
  if (server.role !== "owner") {
    if (entries.length > 0) entries.push({ kind: "separator" });
    entries.push({
      kind: "item",
      label: translate(shell, "serverMenu.leave"),
      icon: "arrow-right",
      danger: true,
      onSelect: actions.leave,
    });
  }
  return entries;
}
