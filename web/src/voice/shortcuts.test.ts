import { afterEach, describe, expect, it } from "vitest";

import { useLocale } from "../i18n/locale.ts";
import {
  asCallShortcuts,
  bindingKeys,
  callShortcut,
  callTip,
  effectiveBinding,
  formatBinding,
  keyName,
  keyPress,
  migratedShortcuts,
  mousePress,
  parseBinding,
  recordShortcut,
  refusalText,
  shortcutKeys,
  shortcutOwner,
  withShortcut,
  type CallAction,
  type CallShortcuts,
  type RecordedPress,
} from "./shortcuts.ts";

afterEach(() => useLocale.setState({ locale: "de" }));

const LINUX = false;
const MAC = true;

describe("bindings", () => {
  it("reads and writes a binding with its modifiers in one order", () => {
    expect(parseBinding("Shift+Control+KeyM")).toEqual({
      ctrl: true,
      alt: false,
      shift: true,
      meta: false,
      code: "KeyM",
    });
    expect(formatBinding(parseBinding("Meta+Shift+Alt+F5")!)).toBe(
      "Alt+Shift+Meta+F5",
    );
    expect(formatBinding(parseBinding("Mouse4")!)).toBe("Mouse4");
    for (const broken of ["", "Control+", "Hyper+KeyM", "Control+Key M"])
      expect(parseBinding(broken), broken).toBeNull();
  });

  it("starts mute, deafen and the own Live on Strg+Umschalt, ⌘⇧ on a Mac, and the others on none", () => {
    const defaults = (mac: boolean) =>
      Object.fromEntries(
        (
          [
            "pushToTalk",
            "mute",
            "deafen",
            "camera",
            "live",
            "leave",
            "voiceInput",
          ] as const
        ).map((action) => {
          const binding = effectiveBinding(action, {}, mac);
          return [action, binding && formatBinding(binding)];
        }),
      );
    expect(defaults(LINUX)).toEqual({
      pushToTalk: null,
      mute: "Control+Shift+KeyM",
      deafen: "Control+Shift+KeyD",
      camera: null,
      live: "Control+Shift+KeyL",
      leave: null,
      voiceInput: null,
    });
    expect(defaults(MAC)).toMatchObject({
      mute: "Shift+Meta+KeyM",
      live: "Shift+Meta+KeyL",
    });
    // Cleared is none, assigned is the user's.
    expect(effectiveBinding("mute", { mute: null }, LINUX)).toBeNull();
    expect(
      formatBinding(
        effectiveBinding("mute", { mute: { key: "F9", label: "" } }, LINUX)!,
      ),
    ).toBe("F9");
  });

  it("keeps only sound stored entries", () => {
    expect(
      asCallShortcuts({
        mute: null,
        deafen: { key: "Shift+Control+KeyX", label: "Xylophon" },
        camera: { key: "not a key" },
        live: "Control+KeyL",
        leave: { key: "F9", label: "Ü" },
        unknown: { key: "F1", label: "" },
      }),
    ).toEqual({
      mute: null,
      deafen: { key: "Control+Shift+KeyX", label: "" },
      leave: { key: "F9", label: "Ü" },
    });
    expect(asCallShortcuts("broken")).toEqual({});
  });
});

describe("settings from before GEL-256", () => {
  it("takes the old push-to-talk key as push-to-talk's shortcut", () => {
    expect(migratedShortcuts({ pttKey: "KeyY", pttKeyLabel: "Z" })).toEqual({
      pushToTalk: { key: "KeyY", label: "Z" },
    });
    expect(migratedShortcuts({ pttKey: "" })).toEqual({});
    // A push-to-talk shortcut stored already wins, a cleared one too.
    expect(
      migratedShortcuts({
        shortcuts: { pushToTalk: null },
        pttKey: "F13",
      }),
    ).toEqual({ pushToTalk: null });
  });
});

describe("pressing a call shortcut", () => {
  const ctrlShift = (code: string, extra: Record<string, boolean> = {}) =>
    keyPress({ code, ctrlKey: true, shiftKey: true, ...extra });

  it("mutes with Strg+Umschalt+M, deafens with D and goes live with L", () => {
    expect(callShortcut(ctrlShift("KeyM"), {}, false, LINUX)).toBe("mute");
    expect(callShortcut(ctrlShift("KeyD"), {}, false, LINUX)).toBe("deafen");
    expect(callShortcut(ctrlShift("KeyL"), {}, false, LINUX)).toBe("live");
    expect(
      callShortcut(
        keyPress({ code: "KeyM", metaKey: true, shiftKey: true }),
        {},
        false,
        MAC,
      ),
    ).toBe("mute");
  });

  it("leaves every other chord alone, and a held key's repeat", () => {
    for (const press of [
      keyPress({ code: "KeyM", ctrlKey: true }),
      keyPress({ code: "KeyM", shiftKey: true }),
      ctrlShift("KeyM", { altKey: true }),
      ctrlShift("KeyM", { metaKey: true }),
      ctrlShift("KeyK"),
    ])
      expect(callShortcut(press, {}, false, LINUX)).toBeNull();
    expect(
      callShortcut({ ...ctrlShift("KeyM"), repeat: true }, {}, false, LINUX),
    ).toBeNull();
    expect(
      callShortcut(
        { ...ctrlShift("KeyD"), isComposing: true },
        {},
        false,
        LINUX,
      ),
    ).toBeNull();
    // Alt Gr types characters: it is nobody's Strg+Alt.
    const shortcuts = { leave: { key: "Control+Alt+KeyQ", label: "" } };
    expect(
      callShortcut(
        keyPress({ code: "KeyQ", ctrlKey: true, altKey: true }),
        shortcuts,
        false,
        LINUX,
      ),
    ).toBe("leave");
    expect(
      callShortcut(
        keyPress({
          code: "KeyQ",
          ctrlKey: true,
          altKey: true,
          getModifierState: (key) => key === "AltGraph",
        }),
        shortcuts,
        false,
        LINUX,
      ),
    ).toBeNull();
  });

  it("answers to assigned keys and side mouse buttons, and not to cleared ones", () => {
    const shortcuts: CallShortcuts = {
      mute: null,
      camera: { key: "Alt+KeyC", label: "" },
      leave: { key: "Mouse5", label: "" },
      voiceInput: { key: "F9", label: "" },
    };
    expect(callShortcut(ctrlShift("KeyM"), shortcuts, false, LINUX)).toBeNull();
    expect(
      callShortcut(
        keyPress({ code: "KeyC", altKey: true }),
        shortcuts,
        false,
        LINUX,
      ),
    ).toBe("camera");
    expect(
      callShortcut(mousePress({ button: 4 })!, shortcuts, false, LINUX),
    ).toBe("leave");
    expect(mousePress({ button: 0 })).toBeNull();
    expect(
      callShortcut(keyPress({ code: "F9" }), shortcuts, false, LINUX),
    ).toBe("voiceInput");
  });

  it("leaves a press push-to-talk holds to push-to-talk, so one press never does both", () => {
    const shortcuts = { pushToTalk: { key: "KeyM", label: "" } };
    expect(callShortcut(ctrlShift("KeyM"), shortcuts, true, LINUX)).toBeNull();
    expect(callShortcut(ctrlShift("KeyD"), shortcuts, true, LINUX)).toBe(
      "deafen",
    );
    // Push-to-talk off: its key is nobody's.
    expect(callShortcut(ctrlShift("KeyM"), shortcuts, false, LINUX)).toBe(
      "mute",
    );
    expect(
      callShortcut(
        ctrlShift("KeyM"),
        { pushToTalk: { key: "ControlLeft", label: "" } },
        true,
        LINUX,
      ),
    ).toBe("mute");
  });
});

describe("recording a shortcut", () => {
  const press = (
    code: string,
    key: string,
    modifiers: Partial<RecordedPress> = {},
  ): RecordedPress => ({
    code,
    key,
    ctrlKey: false,
    altKey: false,
    shiftKey: false,
    metaKey: false,
    altGraph: false,
    ...modifiers,
  });
  const refusal = (
    action: CallAction,
    recorded: RecordedPress,
    mac = LINUX,
  ) => {
    const result = recordShortcut(action, recorded, mac);
    return result.refused ? refusalText(result.refused) : null;
  };

  it("records a combination with the modifiers held, and the character the key typed", () => {
    expect(
      recordShortcut(
        "mute",
        press("KeyY", "z", { ctrlKey: true, shiftKey: true }),
        LINUX,
      ),
    ).toEqual({ shortcut: { key: "Control+Shift+KeyY", label: "Z" } });
    expect(
      recordShortcut("camera", press("Digit1", "!", { altKey: true }), LINUX),
    ).toEqual({ shortcut: { key: "Alt+Digit1", label: "" } });
    expect(recordShortcut("leave", press("Mouse4", ""), LINUX)).toEqual({
      shortcut: { key: "Mouse4", label: "" },
    });
    expect(recordShortcut("pushToTalk", press("KeyV", "v"), LINUX)).toEqual({
      shortcut: { key: "KeyV", label: "V" },
    });
    expect(
      recordShortcut(
        "pushToTalk",
        press("ControlLeft", "", { ctrlKey: true }),
        LINUX,
      ),
    ).toEqual({ shortcut: { key: "ControlLeft", label: "" } });
  });

  it("refuses Enter, Backspace and Alt Gr", () => {
    expect(refusal("pushToTalk", press("Enter", "Enter"))).toBe(
      "Esc, Eingabe und Rücktaste lassen sich nicht belegen.",
    );
    expect(
      refusal("mute", press("Backspace", "Backspace", { ctrlKey: true })),
    ).toBe("Esc, Eingabe und Rücktaste lassen sich nicht belegen.");
    expect(
      refusal(
        "mute",
        press("KeyQ", "@", { altGraph: true, ctrlKey: true, altKey: true }),
      ),
    ).toBe("Mit Alt Gr geht es nicht, Alt Gr schreibt Zeichen.");
    // Windows reports Alt Gr as Strg+Alt; the key typed "@", not "q".
    expect(
      refusal("mute", press("KeyQ", "@", { ctrlKey: true, altKey: true })),
    ).toBe("Mit Alt Gr geht es nicht, Alt Gr schreibt Zeichen.");
    expect(
      refusal("mute", press("KeyQ", "q", { ctrlKey: true, altKey: true })),
    ).toBeNull();
  });

  // GEL-256 review: on a Mac ⌥ types characters, so ⌥L ("@" on a German
  // keyboard) would leave the call while someone types "@".
  it("refuses ⌥ with a key that types on a Mac, but not with ⌘", () => {
    const altGr = "Mit Alt Gr geht es nicht, Alt Gr schreibt Zeichen.";
    expect(refusal("leave", press("KeyL", "@", { altKey: true }), MAC)).toBe(
      altGr,
    );
    expect(refusal("mute", press("KeyE", "Dead", { altKey: true }), MAC)).toBe(
      altGr,
    );
    expect(
      refusal(
        "pushToTalk",
        press("KeyL", "@", { altKey: true, shiftKey: true }),
        MAC,
      ),
    ).toBe(altGr);
    expect(
      recordShortcut(
        "leave",
        press("KeyL", "@", { altKey: true, metaKey: true }),
        MAC,
      ),
    ).toEqual({ shortcut: { key: "Alt+Meta+KeyL", label: "" } });
    expect(
      recordShortcut("camera", press("F5", "F5", { altKey: true }), MAC),
    ).toEqual({ shortcut: { key: "Alt+F5", label: "" } });
  });

  it("refuses a key that types for every action but push-to-talk", () => {
    const typing =
      "Dazu gehört Strg, Alt oder Super, sonst löst die Taste beim Schreiben aus. Allein geht nur eine Taste, die nichts schreibt, etwa F1 bis F24 oder Maustaste 4 und 5.";
    expect(refusal("mute", press("KeyM", "m"))).toBe(typing);
    expect(refusal("mute", press("KeyM", "M", { shiftKey: true }))).toBe(
      typing,
    );
    expect(refusal("pushToTalk", press("KeyM", "m"))).toBeNull();
    for (const code of ["F13", "Pause", "Insert", "CapsLock"])
      expect(refusal("camera", press(code, code)), code).toBeNull();
    expect(refusal("mute", press("ShiftLeft", "", { shiftKey: true }))).toBe(
      "Strg, Alt, Umschalt oder Super allein gehen nur für Push-to-Talk.",
    );
  });

  it("refuses the keys Gelabber uses, and says for what", () => {
    const mod = { ctrlKey: true };
    expect(refusal("mute", press("KeyK", "k", mod))).toBe(
      "Diese Tasten nutzt Gelabber schon: Server, Kanal oder Unterhaltung öffnen.",
    );
    expect(
      refusal("mute", press("Digit7", "/", { ...mod, shiftKey: true })),
    ).toBe("Diese Tasten nutzt Gelabber schon: Diese Übersicht.");
    expect(refusal("mute", press("KeyC", "c", mod))).toBe(
      "Diese Tasten nutzt Gelabber schon: Kopieren.",
    );
    expect(refusal("mute", press("KeyV", "v", { metaKey: true }), MAC)).toBe(
      "Diese Tasten nutzt Gelabber schon: Einfügen.",
    );
    expect(refusal("mute", press("KeyY", "z", mod))).toBe(
      "Diese Tasten nutzt Gelabber schon: Rückgängig.",
    );
    expect(refusal("mute", press("BracketRight", "+", mod))).toBe(
      "Diese Tasten nutzt Gelabber schon: Textgröße.",
    );
    expect(refusal("mute", press("KeyB", "b", mod))).toBe(
      "Diese Tasten nutzt Gelabber schon: Markierten Text fett setzen.",
    );
    expect(
      refusal("mute", press("KeyF", "F", { ...mod, shiftKey: true })),
    ).toMatch(/^Diese Tasten nutzt Gelabber schon: /);
    // GEL-210.
    const both = { ctrlKey: true, altKey: true };
    for (const [recorded, use] of [
      [press("Comma", ",", mod), "Einstellungen öffnen"],
      [press("KeyO", "o", both), "Emoji einfügen"],
      [press("KeyG", "g", both), "GIF suchen"],
      [press("KeyA", "a", both), "Datei anhängen"],
      [press("KeyV", "v", both), "Zum Sprachkanal deines Anrufs"],
      // The key a German keyboard has Y on.
      [
        press("KeyZ", "y", both),
        "Mitgliederliste oder Profil ein- oder ausblenden",
      ],
    ] as const)
      expect(refusal("mute", recorded)).toBe(
        `Diese Tasten nutzt Gelabber schon: ${use}.`,
      );
    // Strg+C on a Mac copies nothing.
    expect(refusal("mute", press("KeyC", "c", mod), MAC)).toBeNull();
  });

  it("refuses the keys the browser keeps", () => {
    const browser = "Diese Tasten behält der Browser für sich.";
    expect(refusal("leave", press("KeyW", "w", { ctrlKey: true }))).toBe(
      browser,
    );
    expect(refusal("leave", press("KeyW", "w", { metaKey: true }), MAC)).toBe(
      browser,
    );
    expect(refusal("leave", press("F5", "F5"))).toBe(browser);
    expect(refusal("leave", press("F4", "F4", { altKey: true }))).toBe(browser);
    expect(
      refusal("leave", press("Tab", "Tab", { ctrlKey: true, shiftKey: true })),
    ).toBe(browser);
  });
});

describe("keys another action has", () => {
  it("finds the action whose keys they are, its default included", () => {
    expect(shortcutOwner("Control+Shift+KeyM", "camera", {}, LINUX)).toBe(
      "mute",
    );
    expect(shortcutOwner("Control+Shift+KeyM", "mute", {}, LINUX)).toBeNull();
    expect(
      shortcutOwner("Control+Shift+KeyM", "camera", { mute: null }, LINUX),
    ).toBeNull();
    expect(
      shortcutOwner(
        "F9",
        "camera",
        { pushToTalk: { key: "F9", label: "" } },
        LINUX,
      ),
    ).toBe("pushToTalk");
  });

  it("moves them: the other action is left with none", () => {
    expect(
      withShortcut(
        {},
        "camera",
        { key: "Control+Shift+KeyM", label: "M" },
        LINUX,
      ),
    ).toEqual({
      camera: { key: "Control+Shift+KeyM", label: "M" },
      mute: null,
    });
    expect(withShortcut({ live: null }, "live", null, LINUX)).toEqual({
      live: null,
    });
  });
});

describe("names", () => {
  it("names keys for the settings", () => {
    expect(keyName("KeyV")).toBe("V");
    expect(keyName("Digit4")).toBe("4");
    expect(keyName("ControlLeft")).toBe("Control links");
    expect(keyName("Numpad0")).toBe("Num 0");
    expect(keyName("Mouse5")).toBe("Maustaste 5");
    useLocale.setState({ locale: "en" });
    expect(keyName("ControlLeft")).toBe("Left Control");
    expect(keyName("ShiftRight")).toBe("Right Shift");
    expect(keyName("Space")).toBe("Space");
    expect(keyName("Mouse4")).toBe("Mouse button 4");
  });

  it("writes the keys the way the platform does", () => {
    const binding = parseBinding("Control+Alt+Shift+Meta+KeyY")!;
    expect(bindingKeys(binding, "Z", LINUX)).toEqual([
      "Strg",
      "Alt",
      "Umschalt",
      "Super",
      "Z",
    ]);
    expect(bindingKeys(binding, "Z", MAC)).toEqual(["⌘", "⌃", "⌥", "⇧", "Z"]);
    expect(shortcutKeys("mute", {}, MAC)).toEqual({
      key: "Shift+Meta+KeyM",
      keys: ["⌘", "⇧", "M"],
      text: "⌘⇧M",
      aria: "Shift+Meta+M",
    });
    expect(shortcutKeys("deafen", {}, LINUX)).toMatchObject({
      text: "Strg+Umschalt+D",
      aria: "Control+Shift+D",
    });
    // A mouse button has no `aria-keyshortcuts`; no key, no keys.
    expect(
      shortcutKeys("leave", { leave: { key: "Mouse4", label: "" } }, LINUX),
    ).toMatchObject({ text: "Maustaste 4", aria: undefined });
    expect(shortcutKeys("camera", {}, LINUX)).toBeNull();
  });

  it("shows the keys under the button's name, and none where there are none", () => {
    expect(callTip("mute", false, "Strg+Umschalt+M")).toEqual({
      label: "Stummschalten",
      detail: "Strg+Umschalt+M",
    });
    expect(callTip("mute", false, null, "V").detail).toBe("Push-to-Talk: V");
    expect(callTip("mute", false, "Strg+Umschalt+M", "V").detail).toBe(
      "Strg+Umschalt+M · Push-to-Talk: V",
    );
    expect(callTip("deafen", true, null).detail).toBe("");
    useLocale.setState({ locale: "en" });
    expect(callTip("mute", true, null).label).toBe("Unmute");
    expect(callTip("deafen", false, null).label).toBe("Deafen");
  });
});
