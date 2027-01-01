// Settings › Tastenkürzel (GEL-256): a key or a key combination for each
// call action.

import { SettingRow, SettingsGroup } from "../components/SettingsRows.tsx";
import { openShortcutSheet } from "../components/shortcutSheetOpen.ts";
import { Button } from "../components/ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";
import { useCallShortcut } from "./settings.ts";
import { ShortcutField } from "./ShortcutField.tsx";
import { CALL_ACTIONS, callActionName, type CallAction } from "./shortcuts.ts";
import { useVoicePolicy } from "./voicePolicy.ts";

export function ShortcutSettings() {
  const t = useT(voiceSettings);
  return (
    <>
      <SettingsGroup title={t("shortcuts.group")} hint={t("shortcuts.where")}>
        {CALL_ACTIONS.map((action) => (
          <ShortcutRow key={action} action={action} />
        ))}
      </SettingsGroup>
      <div className="setting-actions">
        <Button size="sm" onClick={openShortcutSheet}>
          {t("shortcuts.all")}
        </Button>
      </div>
    </>
  );
}

function ShortcutRow({ action }: { action: CallAction }) {
  const t = useT(voiceSettings);
  const keys = useCallShortcut(action);
  const policy = useVoicePolicy();
  // Push-to-talk on without a key: the microphone stays closed.
  const noKey = action === "pushToTalk" && !keys && policy.input === "ptt";
  return (
    <SettingRow
      setting={action === "pushToTalk" ? "push-to-talk" : undefined}
      label={callActionName(action)}
      hint={noKey ? t("ptt.noKeyHint") : null}
    >
      <ShortcutField action={action} />
    </SettingRow>
  );
}
