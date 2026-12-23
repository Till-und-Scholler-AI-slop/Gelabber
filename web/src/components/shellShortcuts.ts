// The workspace's keyboard shortcuts: which key does what, and where each
// one moves to. Apart from the DOM so it can be tested in node. What the
// shortcut sheet says of them: shortcutSheet.ts.

import { translate } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import type { Format } from "../messages/formatting.ts";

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
  | { kind: "settings" }
  | { [K in LetterAction]: { kind: K } }[LetterAction]
  | { kind: "channel" | "unread" | "mention" | "server"; step: 1 | -1 };

/** What Strg+Alt and a letter do, ⌘+⌥ on a Mac. */
const LETTERS = {
  s: "channels",
  o: "emoji",
  g: "gif",
  a: "attach",
  y: "members",
  v: "call",
} as const;

type LetterAction = (typeof LETTERS)[keyof typeof LETTERS];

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
 * list. Strg+Alt (⌘+⌥) and S: fold the channel list, O: emoji picker,
 * G: GIF search, A: attach a file, Y: member list, V: the call's voice
 * channel (GEL-210). Strg+, (also on a Mac, where ⌘+, opens the browser's
 * own settings): settings. Alt+↑/↓: previous or next channel, with
 * Umschalt the previous or next unread one, with Strg/⌘ the previous or
 * next server, with Strg/⌘ and Umschalt the previous or next channel with
 * a mention (GEL-213).
 *
 * Taken, so later shortcuts pick others: Strg/⌘+F and Strg/⌘+Umschalt+F
 * (search, MessagePane), Strg/⌘+B, +I and +U on selected text in a message
 * field (useFormatting.tsx, GEL-333), Strg/⌘+Umschalt+M, +D and +L (the
 * defaults of mute, deafen and the own Live, voice/shortcuts.ts),
 * Strg/⌘+Umschalt+↑/↓ on a server's tile (railOrder.ts, GEL-189),
 * Strg+Umschalt+S (the desktop app's instance switch).
 *
 * Which letters are free with Strg+Alt and ⌘+⌥, checked on 2026-12-22
 * against the published lists of Chrome, Edge and Safari, the key tables in
 * Chrome's and Firefox's source, and the defaults of Windows, macOS, GNOME
 * and KDE. Taken by Chrome or Edge: B, C, F, I, J, L, M, N, P,
 * R, U. By Firefox: K, R, U, X, Z. By the systems: D, H, L, R, T, W. Alt Gr
 * writes a character with E, Q and M on a German keyboard. That leaves A,
 * G, O, V and Y; macOS uses V and Y only in the Finder. S was chosen in
 * GEL-89.
 *
 * Alt Gr is Strg+Alt on Windows, so the key is matched by the letter it
 * writes: an Alt Gr+S that writes ś (Polish) is not the shortcut. On a Mac
 * ⌥ turns S into ß, so ⌘ shortcuts match the key's place instead
 * ([`macLetter`]).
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
    event.ctrlKey &&
    !event.metaKey &&
    !event.altKey &&
    !event.shiftKey &&
    event.key === ","
  )
    return { kind: "settings" };
  if (mod && event.altKey && !event.shiftKey) {
    const letter = event.key.toLowerCase();
    const kind =
      letterAction(letter) ??
      (event.metaKey ? letterAction(macLetter(letter, event.code)) : undefined);
    if (kind) return { kind };
  }
  if (!event.altKey) return null;
  const step =
    event.key === "ArrowDown" ? 1 : event.key === "ArrowUp" ? -1 : null;
  if (step === null) return null;
  if (mod) return { kind: event.shiftKey ? "mention" : "server", step };
  return { kind: event.shiftKey ? "unread" : "channel", step };
}

function letterAction(letter: string): LetterAction | undefined {
  return Object.hasOwn(LETTERS, letter)
    ? LETTERS[letter as keyof typeof LETTERS]
    : undefined;
}

/** The letter of a Mac's key pressed with ⌥. A German keyboard has Y and Z
 * the other way round, which only what they write tells: ¥ and Ω, on both. */
function macLetter(written: string, code: string | undefined): string {
  if (written === "¥") return "y";
  if (written === "ω" || written === "z") return "z";
  return code?.startsWith("Key") ? code.slice(3).toLowerCase() : "";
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
