// The field that shows an action's keys and takes new ones: pressed, it
// records the next key with the modifiers held; "×" takes the keys away.
// Keys another action has move after a question.

import { useEffect, useRef, useState } from "react";

import { confirmAction } from "../components/confirm.ts";
import { CloseIcon } from "../components/Icons.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { translate, useT } from "../i18n/catalog.ts";
import { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";
import { useCallShortcut, useMediaSettings } from "./settings.ts";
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
import "./quality.css";

export function ShortcutField({ action }: { action: CallAction }) {
  const t = useT(voiceSettings);
  const keys = useCallShortcut(action);
  const field = useRef<HTMLDivElement>(null);
  const [recording, setRecording] = useState(false);
  const [refused, setRefused] = useState<string | null>(null);

  useEffect(() => {
    if (!recording) return;
    // A modifier key alone counts once it goes up with nothing pressed
    // while it was down; "" once another key joined it.
    let lone: string | null = null;
    const take = (press: RecordedPress) => {
      setRecording(false);
      const recorded = recordShortcut(action, press);
      if (recorded.refused) setRefused(refusalText(recorded.refused));
      else void assign(action, recorded.shortcut);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopPropagation();
      if (event.repeat) return;
      if (event.code === "Escape") {
        setRecording(false);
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
      if (!press) {
        // Pressed elsewhere: the field is left.
        if (!field.current?.contains(event.target as Node)) setRecording(false);
        return;
      }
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
  }, [recording, action]);

  const name = callActionName(action);
  return (
    <div ref={field} className="shortcut-field">
      <div className="shortcut-field__box">
        <button
          type="button"
          className="ui-field"
          aria-pressed={recording}
          aria-label={`${name}: ${keys?.text ?? t("shortcuts.none")}`}
          onClick={() => {
            setRefused(null);
            setRecording((now) => !now);
          }}
        >
          <span aria-live="polite">
            {recording ? (
              t("ptt.recording")
            ) : keys ? (
              <kbd>{keys.text}</kbd>
            ) : (
              <span className="shortcut-field__none">
                {t("shortcuts.none")}
              </span>
            )}
          </span>
        </button>
        {keys && !recording ? (
          <IconButton
            size="xs"
            label={t("shortcuts.clearAction", { action: name })}
            icon={<CloseIcon size={14} />}
            onClick={() => {
              setRefused(null);
              const { shortcuts, patch } = useMediaSettings.getState();
              patch({ shortcuts: withShortcut(shortcuts, action, null) });
            }}
          />
        ) : null}
      </div>
      <p role="status" className="setting-hint">
        {refused}
      </p>
    </div>
  );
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
