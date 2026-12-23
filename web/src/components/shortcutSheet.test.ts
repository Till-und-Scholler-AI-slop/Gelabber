import { describe, expect, it } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import { callSheetKeys, callShortcut, keyPress } from "../voice/shortcuts.ts";
import { accountStep } from "./accountKeys.ts";
import { enterSends } from "./composerEnter.ts";
import { messageKey } from "./messageKeys.ts";
import { orderStep } from "./railOrder.ts";
import { listStep, rowStep } from "./rowKeys.ts";
import { isMenuKey } from "./rowMenuTrigger.ts";
import {
  FORMAT_KEYS,
  paneJump,
  searchKey,
  shellShortcut,
} from "./shellShortcuts.ts";
import {
  groupRows,
  shortcutGroups,
  type ShortcutGroupId,
  type ShortcutId,
} from "./shortcutSheet.ts";
import { press } from "./shortcutSheet.testing.ts";

const group = (id: ShortcutGroupId, mac = false) =>
  shortcutGroups(mac).find((entry) => entry.id === id);

const all = (mac: boolean, pushToTalkOn = false) =>
  shortcutGroups(
    mac,
    callSheetKeys(
      pushToTalkOn ? { pushToTalk: { key: "Space", label: "" } } : {},
      pushToTalkOn,
      mac,
    ),
  ).flatMap((group) => group.shortcuts);

function inEnglish(run: () => void) {
  setLocale("en", { persist: false });
  try {
    run();
  } finally {
    setLocale("de", { persist: false });
  }
}

describe("the shortcut sheet", () => {
  it("has the groups General, call, writing, messages, lists and viewer", () => {
    expect(shortcutGroups(false).map((entry) => entry.title)).toEqual([
      "Allgemein",
      "Im Sprachkanal",
      "Beim Schreiben",
      "In der Nachrichtenliste",
      "In Menüs und Listen",
      "In der Bildansicht",
    ]);
    for (const entry of shortcutGroups(false))
      expect(entry.shortcuts, entry.title).not.toEqual([]);
  });

  // The key's name follows the interface language: a page cannot read the
  // keyboard's layout.
  it("names its own key as a German keyboard prints it, in English as /", () => {
    const help = (mac: boolean) => group("general", mac)?.shortcuts.at(-1);
    expect(help(false)).toEqual({
      keys: ["Strg", "Umschalt", "7"],
      label: "Diese Übersicht",
    });
    expect(help(true)?.keys).toEqual(["⌘", "⇧", "7"]);
    inEnglish(() => {
      expect(help(false)).toEqual({
        keys: ["Ctrl", "/"],
        label: "This overview",
      });
      expect(help(true)?.keys).toEqual(["⌘", "/"]);
    });
  });

  it("lists the keys of the message field, of menus and of the image viewer", () => {
    const lines = (id: ShortcutGroupId) =>
      group(id)?.shortcuts.map(
        (entry) => `${entry.keys.join("+")}: ${entry.label}`,
      );
    expect(lines("writing")?.slice(0, 4)).toEqual([
      "Eingabe: Nachricht senden oder Bearbeitung speichern",
      "Umschalt+Eingabe: Neue Zeile",
      "Esc: Antwort oder Bearbeitung abbrechen",
      "↑: Im leeren Eingabefeld: letzte eigene Nachricht bearbeiten",
    ]);
    expect(lines("lists")?.slice(0, 4)).toEqual([
      "Umschalt+F10: Menü des Eintrags oder der Nachricht öffnen",
      "Menütaste: Menü des Eintrags oder der Nachricht öffnen",
      "↑ / ↓: Vorheriger oder nächster Eintrag",
      "Pos1 / Ende: Im Menü: erster oder letzter Eintrag",
    ]);
    expect(lines("viewer")).toEqual([
      "← / →: Vorheriges oder nächstes Bild",
      "+ / -: Vergrößern oder verkleinern",
      "0: Ganzes Bild zeigen",
      "Esc: Bildansicht schließen",
    ]);
  });

  it("lists the keys that format selected text", () => {
    const writing = group("writing", true);
    expect(
      writing?.shortcuts.slice(-3).map((entry) => entry.keys.join("")),
    ).toEqual(["⌘B", "⌘I", "⌘U"]);
  });

  it("lists the channel list's key in the sheet", () => {
    const general = shortcutGroups(false)[0]?.shortcuts ?? [];
    const row = general.find(
      (entry) => entry.label === "Kanalliste ein- oder ausblenden",
    );
    expect(row?.keys).toEqual(["Strg", "Alt", "S"]);
  });

  it("names the keys as the keyboard prints them", () => {
    expect(all(false)[0]?.keys).toEqual(["Strg", "K"]);
    expect(all(true)[0]?.keys).toEqual(["⌘", "K"]);
  });

  it("lists the call's keys in a group of their own", () => {
    const voice = (mac: boolean, ...call: Parameters<typeof callSheetKeys>) =>
      shortcutGroups(mac, callSheetKeys(...call)).find(
        (group) => group.title === "Im Sprachkanal",
      );
    expect(
      voice(false, {}, false, false)?.shortcuts.map((entry) =>
        entry.keys.join("+"),
      ),
    ).toEqual([
      "Strg+Umschalt+M",
      "Strg+Umschalt+D",
      "Strg+Umschalt+L",
      "Strg+Alt+V",
      "K",
      "C",
      "M / Leertaste",
    ]);
    // The sheet's keys are the ones the call answers to.
    for (const [code, action] of [
      ["KeyM", "mute"],
      ["KeyD", "deafen"],
      ["KeyL", "live"],
    ] as const)
      expect(
        callShortcut(
          keyPress({ code, ctrlKey: true, shiftKey: true }),
          {},
          false,
          false,
        ),
      ).toBe(action);
    expect(voice(true, {}, false, true)?.shortcuts[0]?.keys).toEqual([
      "⌘",
      "⇧",
      "M",
    ]);
    // Assigned keys show, cleared ones not, in the actions' order.
    expect(
      voice(
        false,
        {
          mute: null,
          camera: { key: "Alt+KeyC", label: "" },
          leave: { key: "F9", label: "" },
        },
        false,
        false,
      )?.shortcuts.map((entry) => `${entry.keys.join("+")} ${entry.label}`),
    ).toEqual([
      "Strg+Umschalt+D Taubschaltung ein oder aus",
      "Alt+C Kamera ein oder aus",
      "Strg+Umschalt+L Live gehen oder Live beenden",
      "F9 Anruf verlassen",
      "Strg+Alt+V Zum Sprachkanal deines Anrufs",
      "K Kino ein oder aus",
      "C Chat öffnen oder schließen",
      "M / Leertaste Im Vollbild: Stummschaltung ein oder aus",
    ]);
    // Push-to-talk's key only while it has one and is on.
    expect(
      all(false, true).find(
        (entry) => entry.label === "Zum Sprechen gedrückt halten",
      )?.keys,
    ).toEqual(["Leertaste"]);
    expect(
      all(false).some(
        (entry) => entry.label === "Zum Sprechen gedrückt halten",
      ),
    ).toBe(false);
  });

  it("lists the keys for mentions, the first unread and the newest message", () => {
    const general = shortcutGroups(false)[0]?.shortcuts ?? [];
    const labels = general.map((entry) => entry.label);
    expect(labels.indexOf("Vorheriger oder nächster Kanal mit Erwähnung")).toBe(
      labels.indexOf("Vorheriger oder nächster ungelesener Kanal") + 1,
    );
    const keysOf = (mac: boolean, label: string) =>
      all(mac)
        .filter((entry) => entry.label === label)
        .map((entry) => entry.keys);
    expect(
      keysOf(false, "Vorheriger oder nächster Kanal mit Erwähnung"),
    ).toEqual([["Strg", "Alt", "Umschalt", "↑ / ↓"]]);
    expect(
      keysOf(true, "Vorheriger oder nächster Kanal mit Erwähnung"),
    ).toEqual([["⌘", "⌥", "⇧", "↑ / ↓"]]);
    const messages = group("messages")?.shortcuts ?? [];
    expect(messages.slice(-3)).toEqual([
      {
        keys: ["Umschalt", "Bild ↑"],
        label: "Zur ersten ungelesenen Nachricht",
      },
      { keys: ["Umschalt", "Bild ↓"], label: "Zur neuesten Nachricht" },
      { keys: ["Strg", "Ende"], label: "Zur neuesten Nachricht" },
    ]);
  });

  it("lists what single keys do to the focused message (GEL-104)", () => {
    const messages = group("messages")?.shortcuts ?? [];
    const keysOf = (label: string) =>
      messages.find((entry) => entry.label === label)?.keys;
    expect(keysOf("Antworten")).toEqual(["R"]);
    expect(keysOf("Eigene Nachricht bearbeiten")).toEqual(["E"]);
    expect(keysOf("Reaktion auswählen")).toEqual(["+"]);
    expect(keysOf("Text kopieren")).toEqual(["C"]);
    expect(keysOf("Nachricht löschen")).toEqual(["Entf / Rücktaste"]);
    expect(keysOf("Nachricht ohne Nachfrage löschen")).toEqual([
      "Umschalt",
      "Entf / Rücktaste",
    ]);
    expect(keysOf("Antworten ohne Benachrichtigung")).toEqual([
      "Umschalt",
      "R",
    ]);
    expect(keysOf("Von der Nachricht zum Eingabefeld")).toEqual(["Esc"]);
  });

  it("lists the keys of GEL-210, the settings' with Control on a Mac too", () => {
    const keysOf = (mac: boolean, label: string) =>
      all(mac)
        .find((entry) => entry.label === label)
        ?.keys.join("+");
    for (const [label, other, mac] of [
      ["Emoji einfügen", "Strg+Alt+O", "⌘+⌥+O"],
      ["GIF suchen", "Strg+Alt+G", "⌘+⌥+G"],
      ["Datei anhängen", "Strg+Alt+A", "⌘+⌥+A"],
      [
        "Mitgliederliste oder Profil ein- oder ausblenden",
        "Strg+Alt+Y",
        "⌘+⌥+Y",
      ],
      ["Zum Sprachkanal deines Anrufs", "Strg+Alt+V", "⌘+⌥+V"],
      ["Einstellungen öffnen", "Strg+,", "⌃+,"],
    ] as const) {
      expect(keysOf(false, label), label).toBe(other);
      expect(keysOf(true, label), label).toBe(mac);
    }
  });

  it("says what Esc does when nothing is open", () => {
    expect(all(false).find((entry) => entry.keys.join() === "Esc")?.label).toBe(
      "Schließen, sonst Unterhaltung als gelesen markieren",
    );
  });

  it("lists Strg+F for the conversation search, not Strg+K (#377)", () => {
    const search = all(false).find(
      (entry) =>
        entry.label ===
        "In der Unterhaltung suchen, zweimal: Suche des Browsers",
    );
    expect(search?.keys).toEqual(["Strg", "F"]);
  });

  it("names keys and shortcuts in English", () => {
    inEnglish(() => {
      const [general, voice] = shortcutGroups(false);
      expect(general?.title).toBe("General");
      expect(voice?.title).toBe("In a voice channel");
      const search = general?.shortcuts.find((row) => row.keys.includes("F"));
      expect(search).toEqual({
        keys: ["Ctrl", "F"],
        label: "Search the conversation, twice: the browser's search",
      });
      expect(group("messages")?.shortcuts.slice(-3)).toEqual([
        {
          keys: ["Shift", "Page Up"],
          label: "Jump to the first unread message",
        },
        { keys: ["Shift", "Page Down"], label: "Jump to the newest message" },
        { keys: ["Ctrl", "End"], label: "Jump to the newest message" },
      ]);
    });
  });
});

// Every key at hand, with every set of modifiers.
const KEYS = [
  ..."abcdefghijklmnopqrstuvwxyz0123456789+-/=.,;'[]\\#<",
  ...["Enter", "Escape", "Tab", " ", "Delete", "Backspace", "Insert"],
  ...["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"],
  ...["Home", "End", "PageUp", "PageDown", "ContextMenu"],
  ...Array.from({ length: 12 }, (_, n) => `F${n + 1}`),
];
const PRESSES = KEYS.flatMap((key) =>
  Array.from({ length: 16 }, (_, held) => ({
    key: held & 1 && key.length === 1 ? key.toUpperCase() : key,
    shiftKey: (held & 1) !== 0,
    altKey: (held & 2) !== 0,
    ctrlKey: (held & 4) !== 0,
    metaKey: (held & 8) !== 0,
  })),
);
type Press = (typeof PRESSES)[number];

/** Handled with Shift as without it: some keyboards need it for them. */
const EITHER_SHIFT = ["/", "+", "ContextMenu"];

/** The presses `handles` takes that no row of these groups names. */
function unlisted(
  groups: readonly ShortcutGroupId[],
  handles: (event: Press) => boolean,
): string[] {
  const rows = groups.flatMap(groupRows);
  return PRESSES.filter(
    (event) =>
      handles(event) &&
      !rows.some(
        ({ on, with: held = [] }) =>
          on.some((key) => key.toLowerCase() === event.key.toLowerCase()) &&
          (held.includes("ctrl")
            ? event.ctrlKey && !event.metaKey
            : held.includes("mod") === (event.ctrlKey || event.metaKey)) &&
          held.includes("alt") === event.altKey &&
          (held.includes("shift") === event.shiftKey ||
            EITHER_SHIFT.includes(event.key)),
      ),
  ).map((event) => JSON.stringify(event));
}

describe("the table of fixed keys", () => {
  const anywhere = { modal: false, inSearch: null };

  it("has a row for every key the workspace answers to", () => {
    expect(
      unlisted(
        ["general", "voice", "writing"],
        (event) => shellShortcut(event) !== null,
      ),
    ).toEqual([]);
    expect(
      unlisted(["general"], (event) => searchKey(event, anywhere) !== null),
    ).toEqual([]);
    expect(
      unlisted(
        ["messages"],
        (event) => paneJump(event, { inText: false }) !== null,
      ),
    ).toEqual([]);
  });

  it("has a row for every key a message, a list and a menu answer to", () => {
    expect(
      unlisted(["messages", "lists"], (event) => messageKey(event) !== null),
    ).toEqual([]);
    const plain = (event: Press) =>
      !event.altKey && !event.ctrlKey && !event.metaKey;
    expect(
      unlisted(["lists"], (event) => plain(event) && isMenuKey(event)),
    ).toEqual([]);
    for (const step of [rowStep, listStep, accountStep])
      expect(
        unlisted(
          ["lists"],
          (event) =>
            plain(event) && !event.shiftKey && step(event.key, 1, 3) !== null,
        ),
        step.name,
      ).toEqual([]);
  });

  it("names the keys the workspace answers to", () => {
    const kinds: Partial<Record<ShortcutId, string>> = {
      switcher: "switcher",
      inbox: "inbox",
      channelList: "channels",
      channel: "channel",
      unreadChannel: "unread",
      mentionChannel: "mention",
      server: "server",
      help: "help",
      settings: "settings",
      memberList: "members",
      callChannel: "call",
      emoji: "emoji",
      gif: "gif",
      attach: "attach",
    };
    for (const [id, kind] of Object.entries(kinds))
      expect(shellShortcut(press(id as ShortcutId))?.kind, id).toBe(kind);
    expect(orderStep(press("moveServer", 0))).toBe(-1);
    expect(orderStep(press("moveServer", 1))).toBe(1);
    expect(searchKey(press("search"), anywhere)).toBe("conversation");
    expect(searchKey(press("searchWide"), anywhere)).toBe("wide");
    expect(paneJump(press("firstUnread"), { inText: false })).toBe(
      "firstUnread",
    );
    for (const id of ["latest", "latestEnd"] as const)
      expect(paneJump(press(id), { inText: false }), id).toBe("latest");
  });

  it("names the keys a message, a menu and the message field answer to", () => {
    expect(messageKey(press("messageReply"))).toEqual({
      does: "reply",
      quiet: false,
    });
    expect(messageKey(press("messageReplyQuiet"))).toEqual({
      does: "reply",
      quiet: true,
    });
    expect(messageKey(press("messageEdit"))?.does).toBe("edit");
    expect(messageKey(press("messageReact"))?.does).toBe("react");
    expect(messageKey(press("messageCopy"))?.does).toBe("copy");
    for (const n of [0, 1]) {
      expect(messageKey(press("messageDelete", n))).toEqual({
        does: "delete",
        skipConfirm: false,
      });
      expect(messageKey(press("messageDeleteNow", n))).toEqual({
        does: "delete",
        skipConfirm: true,
      });
    }
    for (const id of ["entryMenu", "entryMenuKey"] as const)
      expect(isMenuKey(press(id)), id).toBe(true);
    const sends = (id: ShortcutId) =>
      enterSends(
        {
          shiftKey: press(id).shiftKey,
          isComposing: false,
          code: press(id).key,
          coarsePointer: false,
        },
        "Hallo",
        5,
      );
    expect(sends("send")).toBe(true);
    expect(sends("newLine")).toBe(false);
    expect(FORMAT_KEYS).toEqual(
      Object.fromEntries(
        (["bold", "italic", "underline"] as const).map((id) => [
          id,
          press(id).key.toUpperCase(),
        ]),
      ),
    );
  });
});
