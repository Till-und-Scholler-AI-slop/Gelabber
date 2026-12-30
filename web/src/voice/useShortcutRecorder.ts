// Takes the next key or mouse button for one of the call's shortcuts: on
// Settings › Tastenkürzel, and in the microphone's menu for push-to-talk.

import { useEffect, useEffectEvent } from "react";

import { confirmAction } from "../components/confirm.ts";
import { translate } from "../i18n/catalog.ts";
import { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";
import { useMediaSettings } from "./settings.ts";
import {
  bindingKeys,
  bindingText,
  callActionName,
  isModifierCode,
  keyPress,
  mousePress,
  parseBinding,
  recordShortcut,
  refusalText,
  shortcutOwner,
  withShortcut,
  type CallAction,
  type RecordedPress,
  type StoredShortcut,
} from "./shortcuts.ts";

/** Listens while `recording` names an action. Esc ends it without a key;
 * keys another action has move after a question. */
export function useShortcutRecorder(
  recording: CallAction | null,
  handlers: {
    onEnd: () => void;
    onRefused: (action: CallAction, text: string) => void;
  },
): void {
  const end = useEffectEvent(() => handlers.onEnd());
  const refuse = useEffectEvent((action: CallAction, text: string) =>
    handlers.onRefused(action, text),
  );
  useEffect(() => {
    if (!recording) return;
    const action = recording;
    // A modifier key alone counts once it goes up with nothing pressed
    // while it was down; "" once another key joined it.
    let lone: string | null = null;
    const take = (press: RecordedPress) => {
      end();
      const recorded = recordShortcut(action, press);
      if (recorded.refused) refuse(action, refusalText(recorded.refused));
      else void assign(action, recorded.shortcut);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopPropagation();
      if (event.repeat) return;
      if (event.code === "Escape") {
        end();
        return;
      }
      if (isModifierCode(event.code)) {
        // Alt Gr arrives as Strg and then Alt Gr: it is the key pressed.
        const altGr = event.code === "AltRight" && keyPress(event).altGraph;
        lone = lone === null || altGr ? event.code : "";
        return;
      }
      take({ ...keyPress(event), key: event.key });
    };
    const onKeyUp = (event: KeyboardEvent) => {
      if (!isModifierCode(event.code)) return;
      event.preventDefault();
      event.stopPropagation();
      if (lone === event.code)
        take({
          code: event.code,
          key: "",
          ctrlKey: false,
          altKey: false,
          shiftKey: false,
          metaKey: false,
          altGraph: false,
        });
      else if (
        !event.ctrlKey &&
        !event.altKey &&
        !event.shiftKey &&
        !event.metaKey
      )
        lone = null;
    };
    const onMouseDown = (event: MouseEvent) => {
      const press = mousePress(event);
      if (!press) return;
      event.preventDefault();
      event.stopPropagation();
      take({ ...press, key: "" });
    };
    window.addEventListener("keydown", onKeyDown, true);
    window.addEventListener("keyup", onKeyUp, true);
    window.addEventListener("mousedown", onMouseDown, true);
    return () => {
      window.removeEventListener("keydown", onKeyDown, true);
      window.removeEventListener("keyup", onKeyUp, true);
      window.removeEventListener("mousedown", onMouseDown, true);
    };
  }, [recording]);
}

/** Stores the recorded keys, after asking when another action has them. */
async function assign(
  action: CallAction,
  shortcut: StoredShortcut,
): Promise<void> {
  const owner = shortcutOwner(
    shortcut.key,
    action,
    useMediaSettings.getState().shortcuts,
  );
  if (owner) {
    const binding = parseBinding(shortcut.key);
    const keys = binding
      ? bindingText(bindingKeys(binding, shortcut.label))
      : "";
    const move = await confirmAction({
      title: translate(voiceSettings, "shortcuts.moveTitle"),
      message: translate(voiceSettings, "shortcuts.move", {
        keys,
        action: callActionName(owner),
      }),
      confirmLabel: translate(voiceSettings, "shortcuts.moveConfirm"),
      tone: "neutral",
    });
    if (!move) return;
  }
  const { shortcuts, patch } = useMediaSettings.getState();
  patch({ shortcuts: withShortcut(shortcuts, action, shortcut) });
}
