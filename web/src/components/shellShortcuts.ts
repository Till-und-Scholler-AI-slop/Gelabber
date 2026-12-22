// The workspace's keyboard shortcuts: which key does what, and where each
// one moves to. Apart from the DOM so it can be tested in node.

import { translate } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import type { Format } from "../messages/formatting.ts";
import type { CallAction } from "../voice/shortcuts.ts";

/** Strg/⌘ and these format the selected text of a message field
 * (useFormatting.tsx, GEL-333). */
export const FORMAT_KEYS: Partial<Record<Format, string>> = {
  bold: "B",
  italic: "I",
  underline: "U",
};

export type ShellShortcut =
  | { kind: "switcher" }
  | { kind: "inbox" }
  | { kind: "help" }
  | { kind: "channels" }
  | { kind: "channel" | "unread" | "mention" | "server"; step: 1 | -1 };

type Keys = {
  key: string;
  /** The key's place on the keyboard; only ⌘ shortcuts read it. */
  code?: string;
  altKey: boolean;
  ctrlKey: boolean;
  metaKey: boolean;
  shiftKey: boolean;
};

/**
 * Strg/⌘+K: quick switcher. Strg/⌘+I: the inbox (GEL-221). Strg/⌘+/: this
 * list. Strg+Alt+S (⌘+⌥+S):
 * fold the channel list. Alt+↑/↓: previous or next channel, with
 * Umschalt the previous or next unread one, with Strg/⌘ the previous or
 * next server, with Strg/⌘ and Umschalt the previous or next channel with
 * a mention (GEL-213).
 *
 * Taken, so later shortcuts pick others: Strg/⌘+F and Strg/⌘+Umschalt+F
 * (search, MessagePane), Strg/⌘+B, +I and +U on selected text in a message
 * field (useFormatting.tsx, GEL-333), Strg/⌘+Umschalt+M, +D and +L (the
 * defaults of mute, deafen and the own Live, voice/shortcuts.ts),
 * Strg/⌘+Umschalt+↑/↓ on a server's tile (railOrder.ts, GEL-189),
 * Strg+Umschalt+S (the desktop app's instance switch). Strg+Alt+S is in
 * none of the shortcut lists of Chrome, Edge and Firefox (GEL-89; GNOME's
 * screen reader key is Super+Alt+S). Alt Gr is Strg+Alt on Windows, so
 * the key is matched by the letter it writes: an Alt Gr+S that writes ś
 * (Polish) is not the shortcut. On a Mac ⌥ turns S into ß, so ⌘
 * shortcuts match the key's place instead.
 */
export function shellShortcut(event: Keys): ShellShortcut | null {
  const mod = event.ctrlKey || event.metaKey;
  if (
    mod &&
    !event.altKey &&
    !event.shiftKey &&
    event.key.toLowerCase() === "k"
  )
    return { kind: "switcher" };
  if (
    mod &&
    !event.altKey &&
    !event.shiftKey &&
    event.key.toLowerCase() === "i"
  )
    return { kind: "inbox" };
  // "/" needs Umschalt on German keyboards; it is the same key either way.
  if (mod && !event.altKey && event.key === "/") return { kind: "help" };
  if (
    mod &&
    event.altKey &&
    !event.shiftKey &&
    (event.key.toLowerCase() === "s" ||
      (event.metaKey && event.code === "KeyS"))
  )
    return { kind: "channels" };
  if (!event.altKey) return null;
  const step =
    event.key === "ArrowDown" ? 1 : event.key === "ArrowUp" ? -1 : null;
  if (step === null) return null;
  if (mod) return { kind: event.shiftKey ? "mention" : "server", step };
  return { kind: event.shiftKey ? "unread" : "channel", step };
}

/** Strg/⌘+F searches the open conversation, Strg/⌘+Umschalt+F the whole
 * server or all DMs (MessagePane). Not while a modal dialog is open, and
 * Strg/⌘+F not from the field of a conversation search: pressed again there
 * it is the browser's page search (GEL-89). */
export function searchKey(
  event: Keys,
  where: { modal: boolean; inSearch: "conversation" | "wide" | null },
): "conversation" | "wide" | null {
  if (
    !(event.ctrlKey || event.metaKey) ||
    event.altKey ||
    event.key.toLowerCase() !== "f" ||
    where.modal
  )
    return null;
  if (event.shiftKey) return "wide";
  return where.inSearch === "conversation" ? null : "conversation";
}

/** Whether a key writes a character, such as a letter, a digit or `@`
 * (Alt Gr on many keyboards). Space is not one: it scrolls the page or
 * presses what has focus. */
export function typesText(event: Keys & { altGraph?: boolean }): boolean {
  if (event.metaKey) return false;
  if ((event.ctrlKey || event.altKey) && !event.altGraph) return false;
  return [...event.key].length === 1 && event.key.trim() !== "";
}

/**
 * Umschalt+Bild↑: the first unread message of the open conversation.
 * Umschalt+Bild↓ and Strg/⌘+Ende: the newest one (GEL-213). In a field
 * that holds text they keep their meaning there (select, move the caret);
 * from an empty one, such as the empty composer, they go to the
 * conversation.
 */
export function paneJump(
  event: Keys,
  where: { inText: boolean },
): "firstUnread" | "latest" | null {
  if (where.inText || event.altKey) return null;
  const mod = event.ctrlKey || event.metaKey;
  if (event.shiftKey && !mod) {
    if (event.key === "PageUp") return "firstUnread";
    if (event.key === "PageDown") return "latest";
  }
  if (mod && !event.shiftKey && event.key === "End") return "latest";
  return null;
}

/** The neighbour of `index` in a list of `count`, or `null` at its end.
 * From outside the list (-1) the first step goes to either end. */
export function stepIndex(
  count: number,
  index: number,
  step: 1 | -1,
): number | null {
  if (count === 0) return null;
  if (index < 0) return step === 1 ? 0 : count - 1;
  const next = index + step;
  return next < 0 || next >= count ? null : next;
}

/** The next unread entry after `index` in direction `step`, round the
 * end of the list; `null` when nothing else is unread. */
export function nextUnread(
  unread: readonly boolean[],
  index: number,
  step: 1 | -1,
): number | null {
  const count = unread.length;
  for (let offset = 1; offset <= count; offset += 1) {
    const at = (((index + step * offset) % count) + count) % count;
    if (at !== index && unread[at]) return at;
  }
  return null;
}

export function isMac(): boolean {
  if (typeof navigator === "undefined") return false;
  const platform =
    (navigator as { userAgentData?: { platform?: string } }).userAgentData
      ?.platform ?? navigator.platform;
  return /mac|iphone|ipad/i.test(platform);
}

/** Key names as the keyboard prints them. `mod` is the platform's
 * command key: ⌘ on a Mac, else Strg. */
export function keyNames(mac: boolean) {
  if (mac) return { mod: "⌘", ctrl: "⌃", alt: "⌥", shift: "⇧", meta: "⌘" };
  const ctrl = translate(shell, "keys.ctrl");
  return {
    mod: ctrl,
    ctrl,
    alt: translate(shell, "keys.alt"),
    shift: translate(shell, "keys.shift"),
    meta: translate(shell, "keys.super"),
  };
}

export type Shortcut = { keys: string[]; label: string };
export type ShortcutGroup = { title: string; shortcuts: Shortcut[] };

/** The sheet's line for each call action, in the actions' order. */
const CALL_SHEET: Record<CallAction, keyof typeof shell.de> = {
  pushToTalk: "shortcuts.pushToTalk",
  mute: "shortcuts.mute",
  deafen: "shortcuts.deafen",
  camera: "shortcuts.camera",
  live: "shortcuts.live",
  leave: "shortcuts.leave",
  voiceInput: "shortcuts.voiceInput",
};

/** What the shortcut sheet shows, in its order: the workspace's keys, the
 * call's (voice/callShortcuts.ts, kinoKey, VoiceTile), the message fields'
 * (useFormatting.tsx), then the message list's (messageListKeys.ts,
 * messageKeys.ts). `call` has the keys of the call actions that have
 * some (voice/shortcuts.ts callSheetKeys). */
export function shortcutGroups(
  mac: boolean,
  call: Partial<Record<CallAction, string[]>> = {},
): ShortcutGroup[] {
  const { mod, alt, shift } = keyNames(mac);
  const deleteKeys = `${translate(shell, "keys.delete")} / ${translate(shell, "keys.backspace")}`;
  return [
    {
      title: translate(shell, "shortcuts.general"),
      shortcuts: [
        { keys: [mod, "K"], label: translate(shell, "shortcuts.switcher") },
        { keys: [mod, "I"], label: translate(shell, "shortcuts.inbox") },
        { keys: [mod, "F"], label: translate(shell, "shortcuts.search") },
        {
          keys: [mod, shift, "F"],
          label: translate(shell, "shortcuts.searchWide"),
        },
        {
          keys: [mod, alt, "S"],
          label: translate(shell, "shortcuts.channelList"),
        },
        { keys: [alt, "↑ / ↓"], label: translate(shell, "shortcuts.channel") },
        {
          keys: [alt, shift, "↑ / ↓"],
          label: translate(shell, "shortcuts.unreadChannel"),
        },
        {
          keys: [mod, alt, shift, "↑ / ↓"],
          label: translate(shell, "shortcuts.mentionChannel"),
        },
        {
          keys: [mod, alt, "↑ / ↓"],
          label: translate(shell, "shortcuts.server"),
        },
        // On a focused tile of the rail (railOrder.ts, GEL-189).
        {
          keys: [mod, shift, "↑ / ↓"],
          label: translate(shell, "shortcuts.moveServer"),
        },
        // Whatever is open takes Esc first (MessagePane).
        { keys: ["Esc"], label: translate(shell, "shortcuts.escape") },
        {
          keys: [shift, "Esc"],
          label: translate(shell, "shortcuts.serverRead"),
        },
        { keys: [mod, "/"], label: translate(shell, "shortcuts.help") },
      ],
    },
    {
      title: translate(shell, "shortcuts.voice"),
      shortcuts: [
        ...(Object.keys(CALL_SHEET) as CallAction[]).flatMap((action) => {
          const keys = call[action];
          return keys
            ? [{ keys, label: translate(shell, CALL_SHEET[action]) }]
            : [];
        }),
        { keys: ["K"], label: translate(shell, "shortcuts.cinema") },
        { keys: ["C"], label: translate(shell, "shortcuts.voiceChat") },
        {
          keys: [translate(shell, "shortcuts.fullscreenMuteKeys")],
          label: translate(shell, "shortcuts.fullscreenMute"),
        },
      ],
    },
    {
      title: translate(shell, "shortcuts.writing"),
      shortcuts: [
        { keys: [mod, "B"], label: translate(shell, "shortcuts.bold") },
        { keys: [mod, "I"], label: translate(shell, "shortcuts.italic") },
        { keys: [mod, "U"], label: translate(shell, "shortcuts.underline") },
      ],
    },
    {
      title: translate(shell, "shortcuts.messages"),
      shortcuts: [
        { keys: ["↑ / ↓"], label: translate(shell, "shortcuts.message") },
        {
          keys: [
            `${translate(shell, "keys.pageUp")} / ${translate(shell, "keys.pageDown")}`,
          ],
          label: translate(shell, "shortcuts.messagePage"),
        },
        {
          keys: [
            `${translate(shell, "keys.home")} / ${translate(shell, "keys.end")}`,
          ],
          label: translate(shell, "shortcuts.messageEnds"),
        },
        { keys: ["R"], label: translate(shell, "shortcuts.messageReply") },
        { keys: ["E"], label: translate(shell, "shortcuts.messageEdit") },
        { keys: ["+"], label: translate(shell, "shortcuts.messageReact") },
        { keys: ["C"], label: translate(shell, "shortcuts.messageCopy") },
        {
          keys: [deleteKeys],
          label: translate(shell, "shortcuts.messageDelete"),
        },
        {
          keys: [shift, deleteKeys],
          label: translate(shell, "shortcuts.messageDeleteNow"),
        },
        {
          keys: [shift, "F10"],
          label: translate(shell, "shortcuts.messageMenu"),
        },
        {
          keys: [alt, translate(shell, "keys.enter")],
          label: translate(shell, "shortcuts.markUnread"),
        },
        {
          keys: [`Tab / → / ${translate(shell, "keys.enter")}`],
          label: translate(shell, "shortcuts.messageControls"),
        },
        {
          keys: ["← / Esc"],
          label: translate(shell, "shortcuts.messageBack"),
        },
        { keys: ["Esc"], label: translate(shell, "shortcuts.messagesLeave") },
        {
          keys: [shift, translate(shell, "keys.pageUp")],
          label: translate(shell, "shortcuts.firstUnread"),
        },
        {
          keys: [shift, translate(shell, "keys.pageDown")],
          label: translate(shell, "shortcuts.latest"),
        },
        {
          keys: [mod, translate(shell, "keys.end")],
          label: translate(shell, "shortcuts.latest"),
        },
      ],
    },
  ];
}
