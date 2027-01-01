// The one table of the fixed keys: what the shortcut sheet lists, in its
// order. The tests of whatever handles a key read the key from here, so a
// key that changes or appears in the code without its row fails a test.
// The desktop app keeps the same table (overlays/shortcut_sheet.rs).

import { translate } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { currentLocale } from "../i18n/locale.ts";
import type { CallAction } from "../voice/shortcuts.ts";
import { keyNames } from "./shellShortcuts.ts";

type Label = keyof typeof shell.de;

type Keys = {
  /** Held along with the key; `mod` is Strg, on a Mac ⌘, and `ctrl` the
   * Control key on both. */
  with?: readonly ("mod" | "ctrl" | "alt" | "shift")[];
  /** Each key that does it, as `KeyboardEvent.key` has it (letters in
   * upper case). */
  on: readonly string[];
};

type Row = Keys & {
  id: string;
  label: Label;
  /** How a German keyboard writes these keys, where it differs. */
  german?: Keys;
};

type Group = { id: string; title: Label; rows: readonly Row[] };

const SHEET = [
  {
    id: "general",
    title: "shortcuts.general",
    rows: [
      {
        id: "switcher",
        with: ["mod"],
        on: ["K"],
        label: "shortcuts.switcher",
      },
      { id: "inbox", with: ["mod"], on: ["I"], label: "shortcuts.inbox" },
      { id: "search", with: ["mod"], on: ["F"], label: "shortcuts.search" },
      {
        id: "searchWide",
        with: ["mod", "shift"],
        on: ["F"],
        label: "shortcuts.searchWide",
      },
      {
        id: "channelList",
        with: ["mod", "alt"],
        on: ["S"],
        label: "shortcuts.channelList",
      },
      {
        id: "memberList",
        with: ["mod", "alt"],
        on: ["Y"],
        label: "shortcuts.memberList",
      },
      {
        id: "channel",
        with: ["alt"],
        on: ["ArrowUp", "ArrowDown"],
        label: "shortcuts.channel",
      },
      {
        id: "unreadChannel",
        with: ["alt", "shift"],
        on: ["ArrowUp", "ArrowDown"],
        label: "shortcuts.unreadChannel",
      },
      {
        id: "mentionChannel",
        with: ["mod", "alt", "shift"],
        on: ["ArrowUp", "ArrowDown"],
        label: "shortcuts.mentionChannel",
      },
      {
        id: "server",
        with: ["mod", "alt"],
        on: ["ArrowUp", "ArrowDown"],
        label: "shortcuts.server",
      },
      // On a focused tile of the rail (railOrder.ts, GEL-189).
      {
        id: "moveServer",
        with: ["mod", "shift"],
        on: ["ArrowUp", "ArrowDown"],
        label: "shortcuts.moveServer",
      },
      // On a focused row of the channel list (useChannelMoves.ts, GEL-174).
      {
        id: "moveChannel",
        with: ["mod", "shift"],
        on: ["ArrowUp", "ArrowDown"],
        label: "shortcuts.moveChannel",
      },
      // Whatever is open takes Esc first (MessagePane).
      { id: "escape", on: ["Escape"], label: "shortcuts.escape" },
      {
        id: "serverRead",
        with: ["shift"],
        on: ["Escape"],
        label: "shortcuts.serverRead",
      },
      {
        id: "settings",
        with: ["ctrl"],
        on: [","],
        label: "shortcuts.settings",
      },
      {
        id: "help",
        with: ["mod"],
        on: ["/"],
        // A German keyboard has no key for "/": it writes it with this one.
        german: { with: ["mod", "shift"], on: ["7"] },
        label: "shortcuts.help",
      },
    ],
  },
  {
    // The keys of the call's actions come first; the user picks those
    // (voice/shortcuts.ts).
    id: "voice",
    title: "shortcuts.voice",
    rows: [
      {
        id: "callChannel",
        with: ["mod", "alt"],
        on: ["V"],
        label: "shortcuts.callChannel",
      },
      { id: "stageFull", on: ["F"], label: "shortcuts.stageFullscreen" },
      { id: "voiceChat", on: ["C"], label: "shortcuts.voiceChat" },
      {
        id: "fullscreenMute",
        on: ["M", " "],
        label: "shortcuts.fullscreenMute",
      },
    ],
  },
  {
    id: "writing",
    title: "shortcuts.writing",
    rows: [
      { id: "send", on: ["Enter"], label: "shortcuts.send" },
      {
        id: "newLine",
        with: ["shift"],
        on: ["Enter"],
        label: "shortcuts.newLine",
      },
      {
        id: "cancelWriting",
        on: ["Escape"],
        label: "shortcuts.cancelWriting",
      },
      { id: "editLast", on: ["ArrowUp"], label: "shortcuts.editLast" },
      {
        id: "emoji",
        with: ["mod", "alt"],
        on: ["O"],
        label: "shortcuts.emoji",
      },
      { id: "gif", with: ["mod", "alt"], on: ["G"], label: "shortcuts.gif" },
      {
        id: "attach",
        with: ["mod", "alt"],
        on: ["A"],
        label: "shortcuts.attach",
      },
      { id: "bold", with: ["mod"], on: ["B"], label: "shortcuts.bold" },
      { id: "italic", with: ["mod"], on: ["I"], label: "shortcuts.italic" },
      {
        id: "underline",
        with: ["mod"],
        on: ["U"],
        label: "shortcuts.underline",
      },
    ],
  },
  {
    id: "messages",
    title: "shortcuts.messages",
    rows: [
      {
        id: "message",
        on: ["ArrowUp", "ArrowDown"],
        label: "shortcuts.message",
      },
      {
        id: "messagePage",
        on: ["PageUp", "PageDown"],
        label: "shortcuts.messagePage",
      },
      {
        id: "messageEnds",
        on: ["Home", "End"],
        label: "shortcuts.messageEnds",
      },
      { id: "messageReply", on: ["R"], label: "shortcuts.messageReply" },
      {
        id: "messageReplyQuiet",
        with: ["shift"],
        on: ["R"],
        label: "shortcuts.messageReplyQuiet",
      },
      { id: "messageEdit", on: ["E"], label: "shortcuts.messageEdit" },
      { id: "messageReact", on: ["+"], label: "shortcuts.messageReact" },
      { id: "messageCopy", on: ["C"], label: "shortcuts.messageCopy" },
      {
        id: "messageDelete",
        on: ["Delete", "Backspace"],
        label: "shortcuts.messageDelete",
      },
      {
        id: "messageDeleteNow",
        with: ["shift"],
        on: ["Delete", "Backspace"],
        label: "shortcuts.messageDeleteNow",
      },
      {
        id: "markUnread",
        with: ["alt"],
        on: ["Enter"],
        label: "shortcuts.markUnread",
      },
      {
        id: "messageControls",
        on: ["Tab", "ArrowRight", "Enter"],
        label: "shortcuts.messageControls",
      },
      {
        id: "messageBack",
        on: ["ArrowLeft", "Escape"],
        label: "shortcuts.messageBack",
      },
      { id: "messagesLeave", on: ["Escape"], label: "shortcuts.messagesLeave" },
      {
        id: "firstUnread",
        with: ["shift"],
        on: ["PageUp"],
        label: "shortcuts.firstUnread",
      },
      {
        id: "latest",
        with: ["shift"],
        on: ["PageDown"],
        label: "shortcuts.latest",
      },
      {
        id: "latestEnd",
        with: ["mod"],
        on: ["End"],
        label: "shortcuts.latest",
      },
    ],
  },
  {
    id: "lists",
    title: "shortcuts.lists",
    rows: [
      {
        id: "entryMenu",
        with: ["shift"],
        on: ["F10"],
        label: "shortcuts.entryMenu",
      },
      {
        id: "entryMenuKey",
        on: ["ContextMenu"],
        label: "shortcuts.entryMenu",
      },
      { id: "entry", on: ["ArrowUp", "ArrowDown"], label: "shortcuts.entry" },
      { id: "entryEnds", on: ["Home", "End"], label: "shortcuts.entryEnds" },
      {
        id: "entrySide",
        on: ["ArrowLeft", "ArrowRight"],
        label: "shortcuts.entrySide",
      },
    ],
  },
  {
    id: "viewer",
    title: "shortcuts.viewer",
    rows: [
      {
        id: "picture",
        on: ["ArrowLeft", "ArrowRight"],
        label: "shortcuts.picture",
      },
      { id: "pictureZoom", on: ["+", "-"], label: "shortcuts.pictureZoom" },
      { id: "pictureWhole", on: ["0"], label: "shortcuts.pictureWhole" },
      {
        id: "pictureClose",
        on: ["Escape"],
        label: "shortcuts.pictureClose",
      },
    ],
  },
] as const satisfies readonly Group[];

export type ShortcutGroupId = (typeof SHEET)[number]["id"];
export type ShortcutId = (typeof SHEET)[number]["rows"][number]["id"];

export const SHORTCUT_GROUPS: readonly ShortcutGroupId[] = SHEET.map(
  (group) => group.id,
);

/** The rows of a group, for the tests that hold a handler against them. */
export function groupRows(
  id: ShortcutGroupId,
): readonly (Row & { id: ShortcutId })[] {
  return SHEET.find((group) => group.id === id)!.rows;
}

/** What `KeyboardEvent.key` calls the keys that do not print themselves. */
const NAMED: Record<string, Label> = {
  Enter: "keys.enter",
  Home: "keys.home",
  End: "keys.end",
  PageUp: "keys.pageUp",
  PageDown: "keys.pageDown",
  Delete: "keys.delete",
  Backspace: "keys.backspace",
  ContextMenu: "keys.menu",
  " ": "keys.space",
};
const PRINTED: Record<string, string> = {
  ArrowUp: "↑",
  ArrowDown: "↓",
  ArrowLeft: "←",
  ArrowRight: "→",
  Escape: "Esc",
};

function printed(key: string): string {
  const named = NAMED[key];
  return named ? translate(shell, named) : (PRINTED[key] ?? key);
}

const MAC_ORDER = ["ctrl", "alt", "shift", "mod"] as const;

/** A row's keys as the keyboard prints them. */
function shownKeys(row: Row, mac: boolean): string[] {
  const names = keyNames(mac);
  // The interface language, not the keyboard's layout, which a page
  // cannot read.
  const keys = (currentLocale() === "de" && row.german) || row;
  // A Mac prints ⌘ last, right before the key.
  const held = mac
    ? MAC_ORDER.filter((modifier) => keys.with?.includes(modifier))
    : (keys.with ?? []);
  return [
    ...held.map((modifier) => names[modifier]),
    keys.on.map(printed).join(" / "),
  ];
}

export type Shortcut = { keys: string[]; label: string };
export type ShortcutGroup = {
  id: ShortcutGroupId;
  title: string;
  shortcuts: Shortcut[];
};

/** The sheet's line for each call action, in the actions' order. */
const CALL_SHEET: Record<CallAction, Label> = {
  pushToTalk: "shortcuts.pushToTalk",
  mute: "shortcuts.mute",
  deafen: "shortcuts.deafen",
  camera: "shortcuts.camera",
  live: "shortcuts.live",
  leave: "shortcuts.leave",
  voiceInput: "shortcuts.voiceInput",
};

/** What the shortcut sheet shows. `call` has the keys of the call actions
 * that have some (voice/shortcuts.ts callSheetKeys). */
export function shortcutGroups(
  mac: boolean,
  call: Partial<Record<CallAction, string[]>> = {},
): ShortcutGroup[] {
  const chosen = (Object.keys(CALL_SHEET) as CallAction[]).flatMap((action) => {
    const keys = call[action];
    return keys ? [{ keys, label: translate(shell, CALL_SHEET[action]) }] : [];
  });
  return SHEET.map(({ id, title, rows }) => ({
    id,
    title: translate(shell, title),
    shortcuts: [
      ...(id === "voice" ? chosen : []),
      ...rows.map((row) => ({
        keys: shownKeys(row, mac),
        label: translate(shell, row.label),
      })),
    ],
  }));
}
