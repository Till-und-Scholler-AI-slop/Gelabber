// What a navigation row's menu (RowMenu.tsx) offers, as data: the native
// app lists the same entries (desktop/ui/src/screens/shell/row_menu.rs).
import type { NotifyLevel } from "../messages/notifyLevel.ts";
import type { UndoRead } from "../messages/readState.ts";
import {
  MUTES,
  levelChoices,
  mutedLine,
  type Inherited,
  type MutedAbove,
  type Snapshot,
} from "./notificationActions.ts";
import type { NotificationTarget } from "./notificationTarget.ts";
import { translate } from "../i18n/catalog.ts";
import { reports } from "../i18n/catalogs/reports.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { ROLE_COLORS, paletteColor } from "../servers/roles.ts";
import type { PaletteColor, RoleColor } from "../servers/types.ts";

export type MenuIcon =
  | "check-check"
  | "check"
  | "bell"
  | "bell-off"
  | "clock"
  | "gear"
  | "external"
  | "file"
  | "flag"
  | "hash"
  | "image"
  | "info"
  | "keyboard"
  | "more"
  | "pencil"
  | "copy"
  | "phone"
  | "plus"
  | "trash"
  | "link"
  | "smile"
  | "eye"
  | "user"
  | "user-plus"
  | "users"
  | "arrow-right"
  | "arrow-up"
  | "arrow-down"
  | "pin"
  | "folder"
  | "lock"
  | "refresh"
  | "tag"
  | "close";

/** What stands before and after an entry's name. */
type EntryLook = {
  label: string;
  icon?: MenuIcon;
  /** The dot of a presence in the icon's place. */
  presence?: "o" | "i" | "d" | "v";
  /** A second line, e.g. how long a mute still holds. */
  hint?: string;
  /** Muted, at the end of the line, e.g. the time it stands for. */
  detail?: string;
  /** Something new is behind it. */
  dot?: boolean;
};

export type LeafEntry =
  | (EntryLook & {
      kind: "item";
      danger?: boolean;
      /** Shown dimmed and does nothing, e.g. marking read with nothing
       * unread. */
      disabled?: boolean;
      /** What choosing it does, at the end of the line, e.g. "Entfernen"
       * beside a name. */
      action?: string;
      onSelect: () => void;
    })
  | (EntryLook & {
      kind: "radio";
      checked: boolean;
      /** The colour it stands for, as a dot before the label. */
      swatch?: RoleColor;
      onSelect: () => void;
    })
  /** On or off; the menu stays open. */
  | { kind: "check"; label: string; checked: boolean; onSelect: () => void }
  | { kind: "separator" };

/** Unfolds its entries below itself, e.g. the lengths of a mute. */
export type FoldEntry = EntryLook & {
  kind: "fold";
  /** One of several, like a radio entry; absent where it is none. */
  checked?: boolean;
  entries: LeafEntry[];
};

/** An entry of a menu; a submenu holds entries without submenus. */
export type MenuEntry =
  | LeafEntry
  | FoldEntry
  | (EntryLook & { kind: "submenu"; entries: (LeafEntry | FoldEntry)[] });

/** Joins the groups that hold something, with a line between them. */
export function grouped<T extends MenuEntry>(
  ...groups: readonly (readonly T[])[]
): (T | { kind: "separator" })[] {
  return groups
    .filter((group) => group.length > 0)
    .flatMap((group, index) =>
      index === 0 ? [...group] : [{ kind: "separator" as const }, ...group],
    );
}

/** The part of `useNotificationActions` the entries call. */
export type NotificationMenuActions = {
  muted: boolean;
  /** Whether anything is unread to mark read. */
  unread: boolean;
  own: Snapshot;
  inherited: Inherited;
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
 * mark it read, and "Benachrichtigungen" with its level, muting it (or ending
 * the mute, or that of the server or category it is in) and the dialog with
 * the rest. All direct messages together can only be marked read; marking read
 * waits for something unread. `failed` reports a save that did not go through,
 * naming what did not happen.
 */
export function notificationEntries(
  target: NotificationTarget,
  actions: NotificationMenuActions,
  failed: (what: string) => (error: unknown) => void,
): MenuEntry[] {
  const saving = (promise: Promise<unknown>) =>
    void promise.catch(failed(translate(shell, "rowMenu.notSaved")));
  const read: MenuEntry = {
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
  };
  return target.allDms
    ? [read]
    : [read, notificationSubmenu(target, actions, saving)];
}

/** "Benachrichtigungen" in a menu of more. */
function notificationSubmenu(
  target: NotificationTarget,
  actions: NotificationMenuActions,
  saving: (promise: Promise<unknown>) => void,
): MenuEntry {
  const line = muteLine(actions);
  return {
    kind: "submenu",
    label: translate(shell, "rowMenu.notifications"),
    icon: line ? "bell-off" : "bell",
    hint: line,
    entries: notificationChoices(target, actions, saving),
  };
}

/** Why it is quiet, if it is. */
const muteLine = ({ muted, own, mutedAbove }: NotificationMenuActions) =>
  muted
    ? mutedLine(own.muted_until)
    : mutedAbove
      ? translate(shell, "rowMenu.mutedThrough", { name: mutedAbove.name })
      : undefined;

/** The levels, muting, and "Mehr", the dialog: the bell's own menu too. */
export function notificationChoices(
  target: NotificationTarget,
  actions: NotificationMenuActions,
  saving: (promise: Promise<unknown>) => void,
): (LeafEntry | FoldEntry)[] {
  const { muted, mutedAbove } = actions;
  const mute: LeafEntry | FoldEntry = muted
    ? {
        kind: "item",
        label: translate(shell, "rowMenu.unmute"),
        hint: muteLine(actions),
        icon: "bell",
        onSelect: () => saving(actions.unmute()),
      }
    : mutedAbove
      ? // Muting this too would change nothing you notice.
        {
          kind: "item",
          label: translate(
            shell,
            mutedAbove.scope === "server"
              ? "rowMenu.unmuteServer"
              : "rowMenu.unmuteCategory",
          ),
          icon: "bell",
          onSelect: () => saving(actions.unmuteAbove()),
        }
      : {
          kind: "fold",
          label: translate(shell, "rowMenu.muteFor"),
          icon: "bell-off",
          entries: MUTES.map((length) => ({
            kind: "item",
            label: length.label,
            onSelect: () => saving(actions.mute(length.minutes)),
          })),
        };
  return grouped<LeafEntry | FoldEntry>(
    // A conversation has no level of its own: every message is for you.
    target.dm ? [] : levelEntries(target, actions, saving),
    [
      mute,
      {
        kind: "item",
        label: translate(shell, "rowMenu.more"),
        icon: "gear",
        onSelect: actions.openSettings,
      },
    ],
  );
}

/** The levels, the one it gets without a choice marked so. */
const levelEntries = (
  target: NotificationTarget,
  actions: NotificationMenuActions,
  saving: (promise: Promise<unknown>) => void,
): LeafEntry[] =>
  levelChoices(target, actions.own.level, actions.inherited).map(
    ({ level, label, checked }) => ({
      kind: "radio",
      label,
      checked,
      onSelect: () => saving(actions.setLevel(level)),
    }),
  );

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

/** What a server's menu depends on. */
export type ServerMenuFacts = {
  owner: boolean;
  invites: boolean;
  /** May create channels and categories. */
  creates: boolean;
  /** There is a voice channel an event could be in. */
  events: boolean;
  settings: boolean;
  /** A preview of the server as a role (GEL-110): it changes nothing. */
  preview: boolean;
  hideMuted: boolean;
  avatarsOnly: boolean;
  /** There are roles to choose from (GEL-163). */
  chooses: boolean;
  rules: boolean;
  /** What waits there: requests to join, open flags, a running pause. */
  requests: number;
  flags: number;
  paused: boolean;
  /** May pause joins (GEL-157). */
  pauses: boolean;
};

export type ServerMenuActions = {
  invite: () => void;
  createChannel: () => void;
  createCategory: () => void;
  createEvent: () => void;
  toggle: (option: "hideMuted" | "avatarsOnly") => void;
  editProfile: () => void;
  chooseRoles: () => void;
  showRules: () => void;
  openSettings: () => void;
  openRequests: () => void;
  openFlags: () => void;
  pauseJoins: () => void;
  resumeJoins: () => void;
  report: () => void;
  leave: () => void;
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

function folderChoices(choices: FolderChoices): (LeafEntry | FoldEntry)[] {
  const { others, add, create, remove } = choices;
  const entries: (LeafEntry | FoldEntry)[] = [
    {
      kind: "fold",
      label: translate(shell, "railFolder.addTo"),
      icon: "folder",
      entries: [
        ...others.map(({ id, label }) => ({
          kind: "item" as const,
          label,
          icon: "folder" as const,
          onSelect: () => add(id),
        })),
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
  return grouped<MenuEntry>(
    [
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
    ],
    moveEntries(actions.moves),
    [
      {
        kind: "item",
        label: translate(shell, "railFolder.ungroup"),
        icon: "close",
        onSelect: actions.ungroup,
      },
    ],
  );
}

/**
 * A server's menu, the same from its name and from the rail: what waits,
 * inviting and creating, its `notifications` and how it shows, its settings,
 * and leaving it. The owner cannot leave; they delete or hand over the server
 * in its settings.
 */
export function serverEntries(
  facts: ServerMenuFacts,
  actions: ServerMenuActions,
  notifications: MenuEntry[],
  rail: ServerRailActions | null,
): MenuEntry[] {
  const { preview } = facts;
  const item = (
    label: string,
    icon: MenuIcon,
    onSelect: () => void,
  ): LeafEntry => ({ kind: "item", label, icon, onSelect });
  const waiting: MenuEntry[] = [];
  if (facts.requests > 0)
    waiting.push(
      item(
        translate(servers, "overview.joinRequestsWaiting", {
          count: facts.requests,
        }),
        "user-plus",
        actions.openRequests,
      ),
    );
  if (facts.flags > 0)
    waiting.push(
      item(
        translate(reports, "flags.count", { count: facts.flags }),
        "flag",
        actions.openFlags,
      ),
    );
  if (facts.paused)
    waiting.push(
      item(
        translate(shell, "serverMenu.resumeJoins"),
        "lock",
        actions.resumeJoins,
      ),
    );

  const start: MenuEntry[] = [];
  if (facts.invites && !preview)
    start.push(
      item(translate(shell, "serverMenu.invite"), "link", actions.invite),
    );
  if (facts.creates)
    start.push({
      kind: "submenu",
      label: translate(shell, "serverMenu.new"),
      icon: "plus",
      entries: [
        item(
          translate(shell, "serverMenu.channel"),
          "hash",
          actions.createChannel,
        ),
        item(
          translate(shell, "serverMenu.category"),
          "folder",
          actions.createCategory,
        ),
        ...(facts.events && !preview
          ? [
              item(
                translate(shell, "serverMenu.event"),
                "clock",
                actions.createEvent,
              ),
            ]
          : []),
      ],
    });

  const own: MenuEntry[] = [
    ...notifications,
    {
      kind: "submenu",
      label: translate(shell, "serverMenu.view"),
      icon: "eye",
      entries: [
        {
          kind: "check",
          label: translate(shell, "serverMenu.hideMuted"),
          checked: facts.hideMuted,
          onSelect: () => actions.toggle("hideMuted"),
        },
        {
          kind: "check",
          label: translate(shell, "serverMenu.avatarsOnly"),
          checked: facts.avatarsOnly,
          onSelect: () => actions.toggle("avatarsOnly"),
        },
      ],
    },
  ];
  if (!preview)
    own.push(
      item(
        translate(shell, "serverMenu.editProfile"),
        "pencil",
        actions.editProfile,
      ),
    );

  const about: LeafEntry[] = [];
  if (facts.chooses)
    about.push(
      item(
        translate(shell, "serverMenu.chooseRoles"),
        "check",
        actions.chooseRoles,
      ),
    );
  if (facts.rules)
    about.push(
      item(translate(shell, "serverMenu.rules"), "file", actions.showRules),
    );
  if (facts.pauses && !facts.paused)
    about.push(
      item(
        translate(shell, "serverMenu.pauseJoins"),
        "lock",
        actions.pauseJoins,
      ),
    );
  const place =
    rail && !preview
      ? [
          ...moveEntries(rail.moves),
          ...(rail.folders ? folderChoices(rail.folders) : []),
        ]
      : [];
  const report: LeafEntry[] =
    facts.owner || preview
      ? []
      : [item(translate(shell, "serverMenu.report"), "flag", actions.report)];
  const more = grouped<LeafEntry | FoldEntry>(about, place, report);
  const end: MenuEntry[] = [
    facts.settings
      ? item(
          translate(shell, "serverMenu.settings"),
          "gear",
          actions.openSettings,
        )
      : item(
          translate(shell, "serverMenu.members"),
          "users",
          actions.openSettings,
        ),
  ];
  if (more.length > 0)
    end.push({
      kind: "submenu",
      label: translate(shell, "rowMenu.more"),
      icon: "more",
      entries: more,
    });
  const leave: MenuEntry[] =
    facts.owner || preview
      ? []
      : [
          {
            kind: "item",
            label: translate(shell, "serverMenu.leave"),
            icon: "arrow-right",
            danger: true,
            onSelect: actions.leave,
          },
        ];
  return grouped<MenuEntry>(waiting, start, own, end, leave);
}
