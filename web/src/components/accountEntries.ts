// What the account menu under the avatar offers, as data: who you appear to
// be, your profile and messages, help, and the accounts signed in here.
import type { Account } from "../auth/accounts.ts";
import { translate, type Catalog, type TFunction } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import {
  PRESENCE_MODES,
  type ModeDuration,
  type PresenceMode,
} from "../presence/mode.ts";
import { MUTES } from "./notificationActions.ts";
import {
  grouped,
  type FoldEntry,
  type LeafEntry,
  type MenuEntry,
} from "./rowMenuEntries.ts";

type ShellTexts = typeof shell extends Catalog<infer De> ? De : never;

/** The dot each mode shows, as on your avatar. */
const DOT = { auto: "o", idle: "i", dnd: "d", invisible: "v" } as const;

export type AccountFacts = {
  mode: PresenceMode;
  /** "Bis 18:30" while the mode ends by itself. */
  until: string | null;
  /** The server schedules messages (GEL-96). */
  schedules: boolean;
  feedback: boolean;
  /** An answer to your feedback you have not read. */
  reply: boolean;
  /** What is open in Betrieb; `null` for who is no operator. */
  waiting: number | null;
  /** A keyboard to use the shortcuts with. */
  keyboard: boolean;
  /** The desktop app exists for this computer. */
  desktop: boolean;
  /** The installed app has no browser menu to reload with. */
  standalone: boolean;
  accounts: readonly Account[];
  /** No room for another account. */
  full: boolean;
};

export type AccountActions = {
  setStatus: () => void;
  setMode: (mode: PresenceMode, duration?: ModeDuration) => void;
  openProfile: () => void;
  openScheduled: () => void;
  openOperator: () => void;
  openShortcuts: () => void;
  openHelp: () => void;
  openFeedback: () => void;
  openDesktopApp: () => void;
  reload: () => void;
  choose: (account: Account) => void;
  addAccount: () => void;
  signOut: () => void;
  signOutAll: () => void;
};

/** The presence modes (#590); one that hides you or keeps things quiet asks
 * for how long: the lengths a mute offers (GEL-199). */
function modeEntries(
  { mode: current, until }: AccountFacts,
  setMode: AccountActions["setMode"],
): (LeafEntry | FoldEntry)[] {
  return PRESENCE_MODES.map((mode): LeafEntry | FoldEntry => {
    const checked = mode === current;
    const look = {
      label: translate(shell, `presenceMode.${mode}`),
      presence: DOT[mode],
      checked,
    };
    if (mode === "auto")
      return { ...look, kind: "radio", onSelect: () => setMode("auto") };
    const hint =
      checked && until
        ? until
        : mode === "invisible"
          ? translate(shell, "presenceMode.hint.invisible")
          : undefined;
    return {
      ...look,
      ...(hint ? { hint } : {}),
      kind: "fold",
      entries: MUTES.map(({ duration, label }) => ({
        kind: "item",
        label,
        onSelect: () => setMode(mode, duration),
      })),
    };
  });
}

export function accountEntries(
  facts: AccountFacts,
  actions: AccountActions,
): MenuEntry[] {
  const t: TFunction<ShellTexts> = (key, ...args) =>
    translate(shell, key, ...args);
  const item = (
    label: string,
    icon: NonNullable<Extract<LeafEntry, { kind: "item" }>["icon"]>,
    onSelect: () => void,
  ): LeafEntry => ({ kind: "item", label, icon, onSelect });

  const help: LeafEntry[] = [];
  if (facts.keyboard)
    help.push(item(t("shortcuts.title"), "keyboard", actions.openShortcuts));
  help.push(item(t("userPanel.help"), "external", actions.openHelp));
  if (facts.feedback)
    help.push({
      kind: "item",
      label: t("userPanel.feedback"),
      icon: "pencil",
      ...(facts.reply
        ? { dot: true, hint: t("userPanel.feedbackUnread") }
        : {}),
      onSelect: actions.openFeedback,
    });
  if (facts.desktop)
    help.push(
      item(t("userPanel.desktopApp"), "arrow-down", actions.openDesktopApp),
    );
  if (facts.standalone)
    help.push(item(t("userPanel.reload"), "refresh", actions.reload));

  const { accounts } = facts;
  const switching = grouped<LeafEntry>(
    accounts.map((account) => ({
      kind: "radio",
      label: account.name,
      icon: "user",
      hint: `@${account.username}`,
      ...(account.push && accounts.length > 1
        ? { detail: t("accounts.push") }
        : {}),
      checked: account.current,
      onSelect: () => actions.choose(account),
    })),
    [
      {
        kind: "item",
        label: t("accounts.add"),
        icon: "user-plus",
        disabled: facts.full,
        ...(facts.full ? { hint: t("accounts.full") } : {}),
        onSelect: actions.addAccount,
      },
    ],
    accounts.length > 1
      ? [item(t("accounts.signOutAll"), "arrow-right", actions.signOutAll)]
      : [],
  );

  const own: MenuEntry[] = [
    item(t("userPanel.editProfile"), "user", actions.openProfile),
  ];
  if (facts.schedules)
    own.push(
      item(translate(chat, "schedule.title"), "clock", actions.openScheduled),
    );
  if (facts.waiting !== null)
    own.push({
      kind: "item",
      label: t("userPanel.operator"),
      icon: "gear",
      ...(facts.waiting > 0
        ? { detail: String(facts.waiting), dot: true }
        : {}),
      onSelect: actions.openOperator,
    });
  own.push({
    kind: "submenu",
    label: t("userPanel.helpAndFeedback"),
    icon: "info",
    ...(facts.reply ? { dot: true } : {}),
    entries: help,
  });

  return grouped<MenuEntry>(
    [
      item(t("userPanel.setStatus"), "smile", actions.setStatus),
      {
        kind: "submenu",
        label: t("presenceMode.label"),
        presence: DOT[facts.mode],
        detail: t(`presenceMode.${facts.mode}`),
        entries: modeEntries(facts, actions.setMode),
      },
    ],
    own,
    [
      {
        kind: "submenu",
        label: t("accounts.switch"),
        icon: "users",
        entries: switching,
      },
      item(t("userPanel.signOut"), "arrow-right", actions.signOut),
    ],
  );
}
