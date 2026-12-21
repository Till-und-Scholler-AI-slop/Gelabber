// The call's shortcuts (GEL-256): a key or a key combination for each of
// seven call actions, chosen in Settings › Tastenkürzel and kept on this
// device. The desktop app keeps the same shape and the same recording rules.
//
// A binding is a string: the modifiers in the order Control, Alt, Shift,
// Meta, then one `KeyboardEvent.code` or Mouse4/Mouse5, as
// "Control+Shift+KeyM". Equal bindings are equal strings.

import {
  FORMAT_KEYS,
  isMac,
  keyNames,
  searchKey,
  shellShortcut,
  type ShellShortcut,
} from "../components/shellShortcuts.ts";
import { translate } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";

/** The settings rows and the shortcut sheet list them in this order. */
export const CALL_ACTIONS = [
  "pushToTalk",
  "mute",
  "deafen",
  "camera",
  "live",
  "leave",
  "voiceInput",
] as const;

export type CallAction = (typeof CALL_ACTIONS)[number];

export type KeyBinding = {
  ctrl: boolean;
  alt: boolean;
  shift: boolean;
  meta: boolean;
  code: string;
};

/** What is stored for an action the user assigned: the binding, and the
 * character its main key typed when it was recorded (QWERTZ "Z" at
 * `KeyY`), else "". */
export type StoredShortcut = { key: string; label: string };

/** Per action: missing is the default, `null` cleared by the user, an
 * object assigned by the user. */
export type CallShortcuts = Partial<Record<CallAction, StoredShortcut | null>>;

type Modifier = "ctrl" | "alt" | "shift" | "meta";

const MODIFIERS = [
  ["ctrl", "Control"],
  ["alt", "Alt"],
  ["shift", "Shift"],
  ["meta", "Meta"],
] as const satisfies readonly (readonly [Modifier, string])[];

/** Mute, deafen and the own Live start on Strg+Umschalt (⌘⇧ on a Mac) and
 * these keys; the others start with none. */
const DEFAULT_CODES: Partial<Record<CallAction, string>> = {
  mute: "KeyM",
  deafen: "KeyD",
  live: "KeyL",
};

/** The side buttons of a mouse, as the native app names them too. */
const MOUSE_BUTTONS: Record<string, number> = { Mouse4: 3, Mouse5: 4 };

export function parseBinding(text: string): KeyBinding | null {
  const parts = text.split("+");
  const code = parts.pop() ?? "";
  if (!/^[A-Za-z][A-Za-z0-9]*$/.test(code)) return null;
  const binding: KeyBinding = {
    ctrl: false,
    alt: false,
    shift: false,
    meta: false,
    code,
  };
  for (const part of parts) {
    const modifier = MODIFIERS.find(([, name]) => name === part);
    if (!modifier) return null;
    binding[modifier[0]] = true;
  }
  return binding;
}

export function formatBinding(binding: KeyBinding): string {
  return [
    ...MODIFIERS.filter(([modifier]) => binding[modifier]).map(
      ([, name]) => name,
    ),
    binding.code,
  ].join("+");
}

/** The stored shortcuts as far as they are sound: a hand-edited or broken
 * entry falls back to the action's default. */
export function asCallShortcuts(value: unknown): CallShortcuts {
  if (!value || typeof value !== "object") return {};
  const stored = value as Record<string, unknown>;
  const shortcuts: CallShortcuts = {};
  for (const action of CALL_ACTIONS) {
    const entry = stored[action];
    if (entry === null) {
      shortcuts[action] = null;
      continue;
    }
    if (!entry || typeof entry !== "object") continue;
    const { key, label } = entry as Record<string, unknown>;
    const binding = typeof key === "string" ? parseBinding(key) : null;
    if (binding)
      shortcuts[action] = {
        key: formatBinding(binding),
        label: keptKeyLabel(label),
      };
  }
  return shortcuts;
}

/** The binding an action answers to: the user's, else its default. */
export function effectiveBinding(
  action: CallAction,
  shortcuts: CallShortcuts,
  mac: boolean = isMac(),
): KeyBinding | null {
  const stored = shortcuts[action];
  if (stored === null) return null;
  if (stored) return parseBinding(stored.key);
  const code = DEFAULT_CODES[action];
  return code ? { ctrl: !mac, alt: false, shift: true, meta: mac, code } : null;
}

/** The push-to-talk binding for the session, "" for none. */
export function pushToTalkBinding(shortcuts: CallShortcuts): string {
  const binding = effectiveBinding("pushToTalk", shortcuts);
  return binding ? formatBinding(binding) : "";
}

/** Settings stored before GEL-256 had one push-to-talk key. It becomes the
 * push-to-talk shortcut unless one was stored already. */
export function migratedShortcuts(stored: {
  shortcuts?: unknown;
  pttKey?: unknown;
  pttKeyLabel?: unknown;
}): CallShortcuts {
  const shortcuts = asCallShortcuts(stored.shortcuts);
  if (shortcuts.pushToTalk !== undefined) return shortcuts;
  const binding =
    typeof stored.pttKey === "string" ? parseBinding(stored.pttKey) : null;
  return binding
    ? {
        ...shortcuts,
        pushToTalk: {
          key: formatBinding(binding),
          label: keptKeyLabel(stored.pttKeyLabel),
        },
      }
    : shortcuts;
}

/** The fields an app from before GEL-256 reads: push-to-talk's key while it
 * has no modifiers. A combination leaves it without a key there, so its
 * microphone stays closed rather than sending on a lone letter.
 * (remove in v0.28) */
export function legacyPushToTalk(shortcuts: CallShortcuts): {
  pttKey: string;
  pttKeyLabel: string;
} {
  const binding = effectiveBinding("pushToTalk", shortcuts);
  if (!binding || binding.ctrl || binding.alt || binding.shift || binding.meta)
    return { pttKey: "", pttKeyLabel: "" };
  return {
    pttKey: binding.code,
    pttKeyLabel: shortcuts.pushToTalk?.label ?? "",
  };
}

/** Assigns `shortcut` to `action`; another action that had the same keys
 * loses them. `null` clears the action. */
export function withShortcut(
  shortcuts: CallShortcuts,
  action: CallAction,
  shortcut: StoredShortcut | null,
  mac: boolean = isMac(),
): CallShortcuts {
  const owner = shortcut
    ? shortcutOwner(shortcut.key, action, shortcuts, mac)
    : null;
  return {
    ...shortcuts,
    [action]: shortcut,
    ...(owner ? { [owner]: null } : {}),
  };
}

/** The other action whose keys are `key`, if one has them. */
export function shortcutOwner(
  key: string,
  action: CallAction,
  shortcuts: CallShortcuts,
  mac: boolean = isMac(),
): CallAction | null {
  return (
    CALL_ACTIONS.find((other) => {
      if (other === action) return false;
      const binding = effectiveBinding(other, shortcuts, mac);
      return binding !== null && formatBinding(binding) === key;
    }) ?? null
  );
}

// Matching key and mouse events.

/** A key or mouse press as the matching reads it. */
export type Press = {
  code: string;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  metaKey: boolean;
  /** Alt Gr is held: it types characters, so it is nobody's shortcut. */
  altGraph: boolean;
};

const FLAGS = {
  ctrl: "ctrlKey",
  alt: "altKey",
  shift: "shiftKey",
  meta: "metaKey",
} as const satisfies Record<Modifier, keyof Press>;

type EventModifiers = {
  ctrlKey?: boolean;
  altKey?: boolean;
  shiftKey?: boolean;
  metaKey?: boolean;
  getModifierState?: (key: string) => boolean;
};

function pressWith(code: string, event: EventModifiers): Press {
  return {
    code,
    ctrlKey: event.ctrlKey === true,
    altKey: event.altKey === true,
    shiftKey: event.shiftKey === true,
    metaKey: event.metaKey === true,
    altGraph: event.getModifierState?.("AltGraph") === true,
  };
}

export function keyPress(event: EventModifiers & { code: string }): Press {
  return pressWith(event.code, event);
}

/** A mouse press, or null for a button no binding names. */
export function mousePress(
  event: EventModifiers & { button: number },
): Press | null {
  const code = Object.entries(MOUSE_BUTTONS).find(
    ([, button]) => button === event.button,
  )?.[0];
  return code ? pressWith(code, event) : null;
}

function isMouseCode(code: string): boolean {
  return code in MOUSE_BUTTONS;
}

const OWN_MODIFIERS: Record<string, Modifier> = {
  Control: "ctrl",
  Alt: "alt",
  Shift: "shift",
  Meta: "meta",
  OS: "meta",
};

/** The modifier a key is itself: held while it is down. */
function ownModifier(code: string): Modifier | null {
  const match = /^(Control|Alt|Shift|Meta|OS)(Left|Right)$/.exec(code);
  return match ? OWN_MODIFIERS[match[1]] : null;
}

/** Strg, Alt, Umschalt or Super, left or right. */
export function isModifierCode(code: string): boolean {
  return ownModifier(code) !== null;
}

const wants = (binding: KeyBinding, modifier: Modifier) =>
  binding[modifier] || ownModifier(binding.code) === modifier;

const holds = (press: Press, modifier: Modifier) =>
  press[FLAGS[modifier]] || ownModifier(press.code) === modifier;

function sameKey(binding: KeyBinding, press: Press): boolean {
  if (binding.code !== press.code) return false;
  return !(press.altGraph && (binding.ctrl || binding.alt));
}

/** The press is the binding, with no other modifier held. */
function matchesBinding(binding: KeyBinding, press: Press): boolean {
  return (
    sameKey(binding, press) &&
    MODIFIERS.every(([m]) => wants(binding, m) === holds(press, m))
  );
}

/** Push-to-talk holds with its key and modifiers down, whatever else is
 * held: a game's Umschalt to run does not keep the microphone closed. */
export function holdsPushToTalk(binding: KeyBinding, press: Press): boolean {
  return (
    sameKey(binding, press) &&
    MODIFIERS.every(([m]) => !wants(binding, m) || holds(press, m))
  );
}

/** The call action a press starts, other than push-to-talk. A press
 * push-to-talk holds starts none, so one press never does both; key
 * repeat starts none either. */
export function callShortcut(
  press: Press & { repeat?: boolean; isComposing?: boolean },
  shortcuts: CallShortcuts,
  pushToTalkOn: boolean,
  mac: boolean = isMac(),
): Exclude<CallAction, "pushToTalk"> | null {
  if (press.repeat || press.isComposing) return null;
  const ptt = pushToTalkOn
    ? effectiveBinding("pushToTalk", shortcuts, mac)
    : null;
  if (ptt && holdsPushToTalk(ptt, press)) return null;
  for (const action of CALL_ACTIONS) {
    if (action === "pushToTalk") continue;
    const binding = effectiveBinding(action, shortcuts, mac);
    if (binding && matchesBinding(binding, press)) return action;
  }
  return null;
}

/** Whether push-to-talk's binding `key` (or none) holds on this key press,
 * for the stage's and the chat's single keys, which then stay its own. */
export function pushToTalkTakes(
  key: string | null,
  event: EventModifiers & { code: string },
): boolean {
  const binding = key ? parseBinding(key) : null;
  return binding !== null && holdsPushToTalk(binding, keyPress(event));
}

/** Keys that write nothing into a text field. */
export function writesNothing(code: string): boolean {
  return (
    /^(F\d{1,2}|Shift|Control|Alt|Meta|OS|Mouse)/.test(code) ||
    ["CapsLock", "Pause", "ScrollLock", "ContextMenu", "Insert"].includes(code)
  );
}

/** Whether the binding types into a text field: no Strg, Alt or Super, and
 * a key that writes. */
export function bindingTypes(binding: KeyBinding): boolean {
  return (
    !binding.ctrl &&
    !binding.alt &&
    !binding.meta &&
    !writesNothing(binding.code)
  );
}

// Names.

/** The key as the settings show it, when no label was kept. */
export function keyName(code: string): string {
  if (code === "Mouse4") return translate(voice, "pushToTalk.mouse4");
  if (code === "Mouse5") return translate(voice, "pushToTalk.mouse5");
  if (code === "Space") return translate(voice, "pushToTalk.space");
  const key = code
    .replace(/^Key(?=[A-Z]$)/, "")
    .replace(/^Digit(?=\d$)/, "")
    .replace(/^Numpad/, "Num ");
  if (/.Left$/.test(key))
    return translate(voice, "pushToTalk.left", { key: key.slice(0, -4) });
  if (/.Right$/.test(key))
    return translate(voice, "pushToTalk.right", { key: key.slice(0, -5) });
  return key;
}

/** The label kept for a key: only a single printed character. Named keys
 * keep none, so `keyName` names them in the current language, whatever
 * label was stored for them. */
export function keptKeyLabel(label: unknown): string {
  return typeof label === "string" && [...label].length === 1 ? label : "";
}

/** The keys one by one, with the shortcut sheet's names: Strg, Alt,
 * Umschalt, Super, then the key; on a Mac ⌘⌃⌥⇧ first. */
export function bindingKeys(
  binding: KeyBinding,
  label: string,
  mac: boolean = isMac(),
): string[] {
  const names = keyNames(mac);
  const order: readonly Modifier[] = mac
    ? ["meta", "ctrl", "alt", "shift"]
    : ["ctrl", "alt", "shift", "meta"];
  const own = ownModifier(binding.code);
  return [
    ...order.filter((m) => binding[m] && own !== m).map((m) => names[m]),
    label || keyName(binding.code),
  ];
}

/** The keys as one text: "Strg+Umschalt+M", on a Mac "⌘⇧M". */
export function bindingText(keys: readonly string[], mac: boolean = isMac()) {
  return keys.join(mac ? "" : "+");
}

/** An action's keys for the settings, the tooltips and the sheet; null
 * while it has none. `aria` is the `aria-keyshortcuts` value, absent for a
 * mouse button, which that attribute cannot name. */
export type ShortcutKeys = {
  key: string;
  keys: string[];
  text: string;
  aria: string | undefined;
};

export function shortcutKeys(
  action: CallAction,
  shortcuts: CallShortcuts,
  mac: boolean = isMac(),
): ShortcutKeys | null {
  const binding = effectiveBinding(action, shortcuts, mac);
  if (!binding) return null;
  const keys = bindingKeys(binding, shortcuts[action]?.label ?? "", mac);
  return {
    key: formatBinding(binding),
    keys,
    text: bindingText(keys, mac),
    aria: isMouseCode(binding.code)
      ? undefined
      : formatBinding({
          ...binding,
          code: binding.code.replace(/^Key(?=[A-Z]$)|^Digit(?=\d$)/, ""),
        }),
  };
}

/** The call's keys for the shortcut sheet: those assigned, push-to-talk's
 * only while it is on. */
export function callSheetKeys(
  shortcuts: CallShortcuts,
  pushToTalkOn: boolean,
  mac: boolean = isMac(),
): Partial<Record<CallAction, string[]>> {
  return Object.fromEntries(
    CALL_ACTIONS.flatMap((action) => {
      if (action === "pushToTalk" && !pushToTalkOn) return [];
      const keys = shortcutKeys(action, shortcuts, mac)?.keys;
      return keys ? [[action, keys]] : [];
    }),
  );
}

/** The tooltip of the microphone or headset button: what a press does,
 * and beneath it its keys (`shortcut`, none while it has none), with
 * push-to-talk's key while that holds the open microphone. */
export function callTip(
  action: "mute" | "deafen",
  off: boolean,
  shortcut: string | null,
  pushToTalkKey: string | null = null,
): { label: string; detail: string } {
  const label = translate(
    voice,
    action === "mute"
      ? off
        ? "controls.unmute"
        : "controls.mute"
      : off
        ? "controls.undeafen"
        : "controls.deafen",
  );
  const pushToTalk =
    action === "mute" && !off && pushToTalkKey
      ? translate(voice, "controls.pushToTalkDetail", { key: pushToTalkKey })
      : null;
  return {
    label,
    detail: [shortcut, pushToTalk].filter(Boolean).join(" · "),
  };
}

// Recording a binding in the settings.

/** A key press while recording, with the character it typed. */
export type RecordedPress = Press & { key: string };

export type Refusal =
  /** Escape, Enter and Backspace stay what they are. */
  | { kind: "fixed" }
  | { kind: "altGraph" }
  /** A modifier alone is push-to-talk's only. */
  | { kind: "modifierAlone" }
  /** A key that types, without Strg, Alt or Super. */
  | { kind: "typing" }
  /** Gelabber uses the keys for `use`. */
  | { kind: "gelabber"; use: string }
  /** The browser keeps the keys for itself. */
  | { kind: "browser" };

export type Recorded =
  | { shortcut: StoredShortcut; refused?: undefined }
  | { refused: Refusal; shortcut?: undefined };

const FIXED_CODES = ["Escape", "Enter", "NumpadEnter", "Backspace"];

const SHELL_USE: Record<ShellShortcut["kind"], keyof typeof shell.de> = {
  switcher: "shortcuts.switcher",
  inbox: "shortcuts.inbox",
  help: "shortcuts.help",
  channels: "shortcuts.channelList",
  channel: "shortcuts.channel",
  unread: "shortcuts.unreadChannel",
  mention: "shortcuts.mentionChannel",
  server: "shortcuts.server",
};

const FORMAT_USE = {
  bold: "shortcuts.bold",
  italic: "shortcuts.italic",
  underline: "shortcuts.underline",
} as const satisfies Partial<
  Record<keyof typeof FORMAT_KEYS, keyof typeof shell.de>
>;

/** Strg/⌘ and these letters: copy, paste and undo. */
const EDIT_USE: Record<string, keyof typeof voiceSettings.de> = {
  c: "shortcuts.use.copy",
  v: "shortcuts.use.paste",
  z: "shortcuts.use.undo",
};

/** Strg/⌘ and these keys change the text size (GEL-259): Plus, Minus and
 * 0, also where a German keyboard has them. */
const TEXT_SIZE_CODES = [
  "Equal",
  "BracketRight",
  "NumpadAdd",
  "Minus",
  "Slash",
  "NumpadSubtract",
  "Digit0",
  "Numpad0",
];

/** What Gelabber does with these keys, if anything. The workspace's keys
 * are matched as its own handler matches them. */
function gelabberUse(press: RecordedPress, mac: boolean): string | null {
  const workspace = shellShortcut(press);
  if (workspace) return translate(shell, SHELL_USE[workspace.kind]);
  const search = searchKey(press, { modal: false, inSearch: null });
  if (search)
    return translate(
      shell,
      search === "wide" ? "shortcuts.searchWide" : "shortcuts.search",
    );
  const mod = mac ? press.metaKey : press.ctrlKey;
  const other = mac ? press.ctrlKey : press.metaKey;
  if (!mod || other || press.altKey) return null;
  if (TEXT_SIZE_CODES.includes(press.code))
    return translate(voiceSettings, "shortcuts.use.textSize");
  if (press.shiftKey) return null;
  const typed = press.key.toLowerCase();
  const format = (Object.keys(FORMAT_USE) as (keyof typeof FORMAT_USE)[]).find(
    (name) => FORMAT_KEYS[name]?.toLowerCase() === typed,
  );
  if (format) return translate(shell, FORMAT_USE[format]);
  const edit = EDIT_USE[typed];
  return edit ? translate(voiceSettings, edit) : null;
}

/** Keys the browser keeps for itself, "Mod" Strg or ⌘. */
const BROWSER_KEYS = [
  "Mod+KeyW",
  "Mod+KeyT",
  "Mod+KeyN",
  "Mod+Shift+KeyW",
  "Mod+Shift+KeyT",
  "Mod+Shift+KeyN",
  "Mod+Tab",
  "Mod+Shift+Tab",
  "Control+Tab",
  "Control+Shift+Tab",
  "Mod+PageUp",
  "Mod+PageDown",
  "Mod+KeyQ",
  "Mod+KeyR",
  "F5",
  "F11",
  "Alt+F4",
];

function browserKeeps(key: string, mac: boolean): boolean {
  return BROWSER_KEYS.some((reserved) => {
    const binding = parseBinding(
      reserved.replace("Mod", mac ? "Meta" : "Control"),
    );
    return binding !== null && formatBinding(binding) === key;
  });
}

/** The character a key types without modifiers, for a letter or digit. */
function plainCharacter(code: string): string | null {
  const match = /^(?:Key([A-Z])|Digit(\d))$/.exec(code);
  return match ? (match[1] ?? match[2]).toLowerCase() : null;
}

/** The character kept with a recorded key: what it typed, when that is
 * one character that names the key (not Umschalt's "!" for 1, nor ⌥'s
 * "µ" for M). */
function recordedLabel(press: RecordedPress): string {
  if (press.altKey || press.key === " " || [...press.key].length !== 1)
    return "";
  const char = press.key.toUpperCase();
  if (press.shiftKey && !/\p{L}/u.test(char)) return "";
  return keptKeyLabel(char);
}

/** The binding a press records for `action`, or why it is refused. A
 * modifier key's press is the one of it going up with nothing else
 * pressed while it was down. */
export function recordShortcut(
  action: CallAction,
  press: RecordedPress,
  mac: boolean = isMac(),
): Recorded {
  if (FIXED_CODES.includes(press.code)) return { refused: { kind: "fixed" } };
  const typedSomething =
    [...press.key].length === 1 &&
    press.key.trim() !== "" &&
    press.key.toLowerCase() !== plainCharacter(press.code);
  // On a Mac ⌥ types characters ("@" for ⌥L on a German keyboard, or a
  // dead key for an accent) unless ⌘ is held.
  const optionTypes =
    mac &&
    press.altKey &&
    !press.metaKey &&
    (typedSomething || press.key === "Dead");
  if (
    press.altGraph ||
    (press.ctrlKey && press.altKey && typedSomething) ||
    optionTypes
  )
    return { refused: { kind: "altGraph" } };
  // A modifier key is recorded alone, as it went up.
  const alone = ownModifier(press.code) !== null;
  if (alone && action !== "pushToTalk")
    return { refused: { kind: "modifierAlone" } };
  const binding: KeyBinding = {
    ctrl: press.ctrlKey && !alone,
    alt: press.altKey && !alone,
    shift: press.shiftKey && !alone,
    meta: press.metaKey && !alone,
    code: press.code,
  };
  if (action !== "pushToTalk" && bindingTypes(binding))
    return { refused: { kind: "typing" } };
  const use = alone ? null : gelabberUse(press, mac);
  if (use) return { refused: { kind: "gelabber", use } };
  const key = formatBinding(binding);
  if (browserKeeps(key, mac)) return { refused: { kind: "browser" } };
  return { shortcut: { key, label: recordedLabel(press) } };
}

/** Why a recording was refused, in a line for the settings row. */
export function refusalText(refusal: Refusal): string {
  switch (refusal.kind) {
    case "fixed":
      return translate(voiceSettings, "shortcuts.refused.fixed");
    case "altGraph":
      return translate(voiceSettings, "shortcuts.refused.altGraph");
    case "modifierAlone":
      return translate(voiceSettings, "shortcuts.refused.modifierAlone");
    case "typing":
      return translate(voiceSettings, "shortcuts.refused.typing");
    case "gelabber":
      return translate(voiceSettings, "shortcuts.refused.gelabber", {
        use: refusal.use,
      });
    case "browser":
      return translate(voiceSettings, "shortcuts.refused.browser");
  }
}

/** The action's name, as the settings row and the move question say it. */
export function callActionName(action: CallAction): string {
  return translate(voiceSettings, `shortcuts.action.${action}`);
}
