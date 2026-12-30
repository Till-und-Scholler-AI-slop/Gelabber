// Voice activity or push-to-talk, its key and its release delay
// (pushToTalk.ts).

import {
  SettingRow,
  SliderRow,
  StripRow,
} from "../components/SettingsRows.tsx";
import { useT } from "../i18n/catalog.ts";
import { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";
import { PTT_RELEASE_DELAY_MAX, type VoiceInputMode } from "./pushToTalk.ts";
import { useCallShortcut, useMediaSettings } from "./settings.ts";
import { ShortcutField } from "./ShortcutField.tsx";
import { useVoicePolicy } from "./voicePolicy.ts";

export function PushToTalkSettings() {
  const t = useT(voiceSettings);
  const voiceInput = useMediaSettings((s) => s.voiceInput);
  const key = useCallShortcut("pushToTalk");
  const releaseDelay = useMediaSettings((s) => s.pttReleaseDelay);
  const patch = useMediaSettings((s) => s.patch);
  // The call's server may allow push-to-talk only (GEL-84): the choice here
  // stays the user's, and the key is needed all the same.
  const policy = useVoicePolicy();
  return (
    // Found by either name, whichever is on.
    <div data-setting="push-to-talk">
      <StripRow<VoiceInputMode>
        setting="voice-input"
        label={t("ptt.send")}
        hint={
          policy.voiceActivity ? null : (
            <span role="status">{t("ptt.only")}</span>
          )
        }
        options={[
          { value: "activity", label: t("ptt.activity") },
          { value: "ptt", label: t("ptt.ptt") },
        ]}
        value={voiceInput}
        onChange={(mode) => patch({ voiceInput: mode })}
      />
      {policy.input === "ptt" ? (
        <>
          <SettingRow
            label={t("ptt.key")}
            hint={<span role="status">{key ? null : t("ptt.noKeyHint")}</span>}
          >
            <ShortcutField action="pushToTalk" />
          </SettingRow>
          <SliderRow
            id="ptt-release-delay"
            label={t("ptt.releaseDelay")}
            hint={t("ptt.releaseDelayHint")}
            max={PTT_RELEASE_DELAY_MAX}
            step={50}
            value={releaseDelay}
            shown={`${releaseDelay} ms`}
            onChange={(value) => patch({ pttReleaseDelay: value })}
          />
        </>
      ) : null}
    </div>
  );
}
