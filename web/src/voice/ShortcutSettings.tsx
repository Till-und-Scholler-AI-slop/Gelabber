// Settings › Tastenkürzel (GEL-256): a key or a key combination for each
// call action. "Belegen" records the next key with the modifiers held,
// "Leeren" takes the keys away. Keys another action has move after a
// question.

import { useState } from "react";

import { Button } from "../components/ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";
import { useCallShortcut, useMediaSettings } from "./settings.ts";
import { SettingRow, SettingsGroup } from "./settingsLayout.tsx";
import {
  CALL_ACTIONS,
  callActionName,
  withShortcut,
  type CallAction,
} from "./shortcuts.ts";
import { useShortcutRecorder } from "./useShortcutRecorder.ts";
import { useVoicePolicy } from "./voicePolicy.ts";
import "./quality.css";

export function ShortcutSettings() {
  const t = useT(voiceSettings);
  const [recording, setRecording] = useState<CallAction | null>(null);
  const [refused, setRefused] = useState<{
    action: CallAction;
    text: string;
  } | null>(null);

  useShortcutRecorder(recording, {
    onEnd: () => setRecording(null),
    onRefused: (action, text) => setRefused({ action, text }),
  });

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
