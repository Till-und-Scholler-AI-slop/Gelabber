import { describe, expect, it } from "vitest";

import { unreadKind, type Badge } from "../messages/notifyLevel.ts";
import {
  nextUnread,
  paneJump,
  searchKey,
  shellShortcut,
  shortcutGroups,
  stepIndex,
  typesText,
} from "./shellShortcuts.ts";
import { callSheetKeys, callShortcut, keyPress } from "../voice/shortcuts.ts";
import { setLocale } from "../i18n/locale.ts";

const keys = (
  key: string,
  mods: Partial<
    Record<"altKey" | "ctrlKey" | "metaKey" | "shiftKey", boolean>
  > = {},
) => ({
  key,
  altKey: false,
  ctrlKey: false,
  metaKey: false,
  shiftKey: false,
  ...mods,
});

describe("shell shortcuts", () => {
  it("tells keys that write a character from the others", () => {
    expect(typesText(keys("a"))).toBe(true);
    expect(typesText(keys("Ä", { shiftKey: true }))).toBe(true);
    expect(typesText(keys("7"))).toBe(true);
    // Alt Gr+Q on a German keyboard reports Strg and Alt.
    expect(
      typesText({
        ...keys("@", { ctrlKey: true, altKey: true }),
        altGraph: true,
      }),
    ).toBe(true);
    expect(typesText(keys("a", { ctrlKey: true }))).toBe(false);
    expect(typesText(keys("a", { altKey: true }))).toBe(false);
    expect(typesText(keys("a", { metaKey: true }))).toBe(false);
    expect(typesText(keys(" "))).toBe(false);
    expect(typesText(keys("Enter"))).toBe(false);
    expect(typesText(keys("ArrowDown"))).toBe(false);
  });

  it("opens the switcher with Strg+K or ⌘+K", () => {
    expect(shellShortcut(keys("k", { ctrlKey: true }))).toEqual({
      kind: "switcher",
    });
    expect(shellShortcut(keys("K", { metaKey: true }))).toEqual({
      kind: "switcher",
    });
    expect(shellShortcut(keys("k"))).toBeNull();
    expect(shellShortcut(keys("k", { ctrlKey: true, shiftKey: true }))).toBe(
      null,
    );
  });

  it("opens the shortcut list with Strg+/, with or without Umschalt", () => {
    expect(shellShortcut(keys("/", { ctrlKey: true }))).toEqual({
      kind: "help",
    });
    expect(shellShortcut(keys("/", { ctrlKey: true, shiftKey: true }))).toEqual(
      { kind: "help" },
    );
  });

  it("folds the channel list with Strg+Alt+S or ⌘+⌥+S", () => {
    const channels = { kind: "channels" };
    expect(shellShortcut(keys("s", { ctrlKey: true, altKey: true }))).toEqual(
      channels,
    );
    expect(shellShortcut(keys("S", { ctrlKey: true, altKey: true }))).toEqual(
      channels,
    );
    // ⌥ turns S into ß on a Mac; the key's place still counts.
    expect(
      shellShortcut({
        ...keys("ß", { metaKey: true, altKey: true }),
        code: "KeyS",
      }),
    ).toEqual(channels);
    // Alt Gr+S writes ś on a Polish keyboard: that is typing.
    expect(
      shellShortcut({
        ...keys("ś", { ctrlKey: true, altKey: true }),
        code: "KeyS",
      }),
    ).toBeNull();
    expect(shellShortcut(keys("s", { altKey: true }))).toBeNull();
    expect(shellShortcut(keys("s", { ctrlKey: true }))).toBeNull();
    expect(
      shellShortcut(keys("S", { ctrlKey: true, altKey: true, shiftKey: true })),
    ).toBeNull();
  });

  // GEL-221.
  it("opens the inbox with Strg+I or ⌘+I, as the sheet lists it", () => {
    expect(shellShortcut(keys("i", { ctrlKey: true }))).toEqual({
      kind: "inbox",
    });
    expect(shellShortcut(keys("I", { metaKey: true }))).toEqual({
      kind: "inbox",
    });
    expect(shellShortcut(keys("i"))).toBeNull();
    expect(shellShortcut(keys("i", { ctrlKey: true, shiftKey: true }))).toBe(
      null,
    );
    expect(shellShortcut(keys("i", { ctrlKey: true, altKey: true }))).toBe(
      null,
    );
    const row = shortcutGroups(true)[0]?.shortcuts.find(
      (entry) => entry.label === "Posteingang öffnen",
    );
    expect(row?.keys).toEqual(["⌘", "I"]);
  });

  it("lists the keys that format selected text", () => {
    const writing = shortcutGroups(true).find(
      (group) => group.title === "Beim Schreiben",
    );
    expect(writing?.shortcuts.map((entry) => entry.keys.join(""))).toEqual([
      "⌘B",
      "⌘I",
      "⌘U",
    ]);
  });

  it("opens the search for the conversation, or with Umschalt for all of it", () => {
    const outside = { modal: false, inSearch: null };
    const f = keys("f", { ctrlKey: true });
    const shifted = keys("F", { ctrlKey: true, shiftKey: true });
    expect(searchKey(f, outside)).toBe("conversation");
    expect(searchKey(keys("F", { metaKey: true }), outside)).toBe(
      "conversation",
    );
    expect(searchKey(shifted, outside)).toBe("wide");
    expect(
      searchKey(keys("f", { metaKey: true, shiftKey: true }), outside),
    ).toBe("wide");
    expect(searchKey(keys("f"), outside)).toBeNull();
    expect(searchKey(keys("F", { shiftKey: true }), outside)).toBeNull();
    expect(searchKey(f, { ...outside, modal: true })).toBeNull();
    expect(searchKey(shifted, { ...outside, modal: true })).toBeNull();
  });

  it("leaves a second Strg+F to the browser's page search", () => {
    const f = keys("f", { ctrlKey: true });
    expect(searchKey(f, { modal: false, inSearch: "conversation" })).toBeNull();
    expect(searchKey(f, { modal: false, inSearch: "wide" })).toBe(
      "conversation",
    );
  });

  it("lists the channel list's key in the sheet", () => {
    const general = shortcutGroups(false)[0]?.shortcuts ?? [];
    const row = general.find(
      (entry) => entry.label === "Kanalliste ein- oder ausblenden",
    );
    expect(row?.keys).toEqual(["Strg", "Alt", "S"]);
    const [mod, alt, letter] = row?.keys ?? [];
    expect(
      shellShortcut(
        keys(letter!.toLowerCase(), {
          ctrlKey: mod === "Strg",
          altKey: alt === "Alt",
        }),
      ),
    ).toEqual({ kind: "channels" });
  });

  it("steps through channels, unread channels and servers with Alt", () => {
    expect(shellShortcut(keys("ArrowDown", { altKey: true }))).toEqual({
      kind: "channel",
      step: 1,
    });
    expect(
      shellShortcut(keys("ArrowUp", { altKey: true, shiftKey: true })),
    ).toEqual({ kind: "unread", step: -1 });
    expect(
      shellShortcut(keys("ArrowDown", { altKey: true, ctrlKey: true })),
    ).toEqual({ kind: "server", step: 1 });
    expect(shellShortcut(keys("ArrowDown"))).toBeNull();
    expect(shellShortcut(keys("ArrowLeft", { altKey: true }))).toBeNull();
  });

  it("steps through channels with a mention with Strg+Alt+Umschalt or ⌘+⌥+⇧", () => {
    expect(
      shellShortcut(
        keys("ArrowUp", { ctrlKey: true, altKey: true, shiftKey: true }),
      ),
    ).toEqual({ kind: "mention", step: -1 });
    expect(
      shellShortcut(
        keys("ArrowDown", { metaKey: true, altKey: true, shiftKey: true }),
      ),
    ).toEqual({ kind: "mention", step: 1 });
  });

  it("finds the next channel with a mention round the end, past those only unread", () => {
    const badges: Badge[] = [
      { count: 2, dot: true },
      { count: 0, dot: true },
      { count: 0, dot: false },
      { count: 1, dot: false },
    ];
    const mentions = badges.map((badge) => unreadKind(badge) === "mention");
    expect(nextUnread(mentions, 0, 1)).toBe(3);
    expect(nextUnread(mentions, 3, 1)).toBe(0);
    expect(nextUnread(mentions, 3, -1)).toBe(0);
    expect(nextUnread(mentions, 1, -1)).toBe(0);
    // Only a dot: unread, no mention.
    expect(badges.map(unreadKind)).toEqual([
      "mention",
      "unread",
      null,
      "mention",
    ]);
  });

  it("jumps to the first unread or the newest message, unless a field holds text", () => {
    const outside = { inText: false };
    expect(paneJump(keys("PageUp", { shiftKey: true }), outside)).toBe(
      "firstUnread",
    );
    expect(paneJump(keys("PageDown", { shiftKey: true }), outside)).toBe(
      "latest",
    );
    expect(paneJump(keys("End", { ctrlKey: true }), outside)).toBe("latest");
    expect(paneJump(keys("End", { metaKey: true }), outside)).toBe("latest");
    // In a field with text they select or move the caret there.
    for (const event of [
      keys("PageUp", { shiftKey: true }),
      keys("PageDown", { shiftKey: true }),
      keys("End", { ctrlKey: true }),
    ])
      expect(paneJump(event, { inText: true })).toBeNull();
    // Other keys and other modifiers are not these.
    expect(paneJump(keys("PageUp"), outside)).toBeNull();
    expect(paneJump(keys("End"), outside)).toBeNull();
    expect(
      paneJump(keys("End", { ctrlKey: true, shiftKey: true }), outside),
    ).toBeNull();
    expect(
      paneJump(keys("PageUp", { shiftKey: true, altKey: true }), outside),
    ).toBeNull();
    expect(
      paneJump(keys("PageDown", { shiftKey: true, ctrlKey: true }), outside),
    ).toBeNull();
  });

  it("stops at the ends of a list", () => {
    expect(stepIndex(3, 1, 1)).toBe(2);
    expect(stepIndex(3, 2, 1)).toBeNull();
    expect(stepIndex(3, 0, -1)).toBeNull();
    expect(stepIndex(3, -1, 1)).toBe(0);
    expect(stepIndex(3, -1, -1)).toBe(2);
    expect(stepIndex(0, -1, 1)).toBeNull();
  });

  it("finds the next unread entry round the end of the list", () => {
    const unread = [true, false, false, true];
    expect(nextUnread(unread, 0, 1)).toBe(3);
    expect(nextUnread(unread, 3, 1)).toBe(0);
    expect(nextUnread(unread, 0, -1)).toBe(3);
    expect(nextUnread([true, false], 0, 1)).toBeNull();
    expect(nextUnread([false, true], -1, 1)).toBe(1);
  });

  const all = (mac: boolean, pushToTalkOn = false) =>
    shortcutGroups(
      mac,
      callSheetKeys(
        pushToTalkOn ? { pushToTalk: { key: "Space", label: "" } } : {},
        pushToTalkOn,
        mac,
      ),
    ).flatMap((group) => group.shortcuts);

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
    const messages = shortcutGroups(false).at(-1)?.shortcuts ?? [];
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
    const messages = shortcutGroups(false).at(-1)?.shortcuts ?? [];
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
    expect(keysOf("Menü der Nachricht öffnen")).toEqual(["Umschalt", "F10"]);
    expect(keysOf("Von der Nachricht zum Eingabefeld")).toEqual(["Esc"]);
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
    expect(shellShortcut(keys("f", { ctrlKey: true }))).toBeNull();
  });

  it("names keys and shortcuts in English", () => {
    setLocale("en", { persist: false });
    try {
      const [general, voice] = shortcutGroups(false);
      expect(general?.title).toBe("General");
      expect(voice?.title).toBe("In a voice channel");
      const search = general?.shortcuts.find((row) => row.keys.includes("F"));
      expect(search).toEqual({
        keys: ["Ctrl", "F"],
        label: "Search the conversation, twice: the browser's search",
      });
      expect(shortcutGroups(false).at(-1)?.shortcuts.slice(-3)).toEqual([
        {
          keys: ["Shift", "Page Up"],
          label: "Jump to the first unread message",
        },
        { keys: ["Shift", "Page Down"], label: "Jump to the newest message" },
        { keys: ["Ctrl", "End"], label: "Jump to the newest message" },
      ]);
    } finally {
      setLocale("de", { persist: false });
    }
  });
});
