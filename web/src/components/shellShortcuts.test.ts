import { describe, expect, it } from "vitest";

import { unreadKind, type Badge } from "../messages/notifyLevel.ts";
import {
  nextUnread,
  paneJump,
  searchKey,
  shellShortcut,
  stepIndex,
  typesText,
} from "./shellShortcuts.ts";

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

  it("opens tools, the member list and the call with Strg+Alt or ⌘+⌥", () => {
    // What ⌥ makes of the letter on a German and an English Mac.
    for (const [letter, written, kind] of [
      ["o", "ø", "emoji"],
      ["g", "©", "gif"],
      ["a", "å", "attach"],
      ["v", "√", "call"],
      ["y", "¥", "members"],
    ] as const) {
      const held = { ctrlKey: true, altKey: true };
      expect(shellShortcut(keys(letter, held))).toEqual({ kind });
      expect(shellShortcut(keys(letter.toUpperCase(), held))).toEqual({ kind });
      const code = `Key${letter.toUpperCase()}`;
      expect(
        shellShortcut({
          ...keys(written, { metaKey: true, altKey: true }),
          code,
        }),
        written,
      ).toEqual({ kind });
      expect(shellShortcut(keys(letter, { ctrlKey: true }))).toBeNull();
      expect(shellShortcut(keys(letter, { altKey: true }))).toBeNull();
      expect(
        shellShortcut(keys(letter, { ...held, shiftKey: true })),
      ).toBeNull();
    }
    // Alt Gr+O writes ó on a Polish keyboard.
    expect(
      shellShortcut({
        ...keys("ó", { ctrlKey: true, altKey: true }),
        code: "KeyO",
      }),
    ).toBeNull();
  });

  it("takes Y by its letter on a German Mac, where Z is in its place", () => {
    const pressed = (key: string, code: string) =>
      shellShortcut({ ...keys(key, { metaKey: true, altKey: true }), code });
    expect(pressed("¥", "KeyZ")).toEqual({ kind: "members" });
    expect(pressed("Ω", "KeyY")).toBeNull();
  });

  it("opens the settings with Strg+, but leaves ⌘+, to the browser", () => {
    expect(shellShortcut(keys(",", { ctrlKey: true }))).toEqual({
      kind: "settings",
    });
    expect(shellShortcut(keys(",", { metaKey: true }))).toBeNull();
    expect(shellShortcut(keys(","))).toBeNull();
    expect(
      shellShortcut(keys(",", { ctrlKey: true, altKey: true })),
    ).toBeNull();
  });

  // GEL-221.
  it("opens the inbox with Strg+I or ⌘+I", () => {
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
});
