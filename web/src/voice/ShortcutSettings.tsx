// Settings › Tastenkürzel (GEL-256): a key or a key combination for each
// call action. "Belegen" records the next key with the modifiers held,
// "Leeren" takes the keys away. Keys another action has move after a
// question.

import { useEffect, useState } from "react";

import { confirmAction } from "../components/confirm.ts";
import { Button } from "../components/ui/Button.tsx";
import { translate, useT } from "../i18n/catalog.ts";
import { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";
import { useCallShortcut, useMediaSettings } from "./settings.ts";
import { SettingRow, SettingsGroup } from "./settingsLayout.tsx";
import {
  bindingKeys,
  bindingText,
  CALL_ACTIONS,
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
import { useVoicePolicy } from "./voicePolicy.ts";
import "./quality.css";

export function ShortcutSettings() {
  const t = useT(voiceSettings);
  const [recording, setRecording] = useState<CallAction | null>(null);
  const [refused, setRefused] = useState<{
    action: CallAction;
    text: string;
  } | null>(null);

  useEffect(() => {
    if (!recording) return;
    const action = recording;
    // A modifier key alone counts once it goes up with nothing pressed
    // while it was down; "" once another key joined it.
    let lone: string | null = null;
    const take = (press: RecordedPress) => {
      setRecording(null);
      const recorded = recordShortcut(action, press);
      if (recorded.refused)
        setRefused({ action, text: refusalText(recorded.refused) });
      else void assign(action, recorded.shortcut);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopPropagation();
      if (event.repeat) return;
      if (event.code === "Escape") {
        setRecording(null);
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

  return (
    <div className="media-settings-form text-left">
      <SettingsGroup title={t("shortcuts.group")}>
        {CALL_ACTIONS.map((action) => (
          <ShortcutRow
            key={action}
            action={action}
            recording={recording === action}
            refused={refused?.action === action ? refused.text : null}
            onRecord={() => {
              setRefused(null);
              setRecording((now) => (now === action ? null : action));
            }}
            onClear={() => {
              setRefused(null);
              setRecording(null);
              const { shortcuts, patch } = useMediaSettings.getState();
              patch({ shortcuts: withShortcut(shortcuts, action, null) });
            }}
          />
        ))}
      </SettingsGroup>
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

function ShortcutRow({
  action,
  recording,
  refused,
  onRecord,
  onClear,
}: {
  action: CallAction;
  recording: boolean;
  refused: string | null;
  onRecord: () => void;
  onClear: () => void;
}) {
  const t = useT(voiceSettings);
  const keys = useCallShortcut(action);
  const policy = useVoicePolicy();
  // Push-to-talk on without a key: the microphone stays closed.
  const noKey = action === "pushToTalk" && !keys && policy.input === "ptt";
  return (
    <SettingRow label={callActionName(action)}>
      <div className="media-actions">
        <p className="media-row-text" aria-live="polite">
          {recording ? (
            t("ptt.recording")
          ) : keys ? (
            <kbd>{keys.text}</kbd>
          ) : (
            t("shortcuts.none")
          )}
        </p>
        <span className="shortcut-buttons">
          <Button size="sm" aria-pressed={recording} onClick={onRecord}>
            {t("shortcuts.assign")}
          </Button>
          <Button size="sm" variant="ghost" disabled={!keys} onClick={onClear}>
            {t("shortcuts.clear")}
          </Button>
        </span>
      </div>
      <p role="status" className="media-hint">
        {refused ?? (noKey ? t("ptt.noKeyHint") : t("shortcuts.where"))}
      </p>
    </SettingRow>
  );
}
