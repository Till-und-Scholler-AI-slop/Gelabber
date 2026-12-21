// Voice activity or push-to-talk and its release delay (pushToTalk.ts). The
// key is chosen with the call's other shortcuts (ShortcutSettings.tsx).

import { Link } from "@tanstack/react-router";

import { useT } from "../i18n/catalog.ts";
import { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";
import { ChipGroup } from "../components/ui/ChipGroup.tsx";
import { PTT_RELEASE_DELAY_MAX, type VoiceInputMode } from "./pushToTalk.ts";
import { useCallShortcut, useMediaSettings } from "./settings.ts";
import { SettingRow, Slider } from "./settingsLayout.tsx";
import { useVoicePolicy } from "./voicePolicy.ts";

const MODES = {
  activity: {
    label: "ptt.activity",
    hint: "ptt.activityHint",
  },
  ptt: {
    label: "ptt.ptt",
    hint: "ptt.pttHint",
  },
} as const satisfies Record<
  VoiceInputMode,
  { label: keyof typeof voiceSettings.de; hint: keyof typeof voiceSettings.de }
>;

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
    <>
      <SettingRow label={t("ptt.send")}>
        <ChipGroup<VoiceInputMode>
          label={t("ptt.modeLabel")}
          options={(Object.keys(MODES) as VoiceInputMode[]).map((mode) => ({
            value: mode,
            label: t(MODES[mode].label),
          }))}
          value={voiceInput}
          onChange={(mode) => patch({ voiceInput: mode })}
        />
        <p className="media-hint">{t(MODES[voiceInput].hint)}</p>
        {!policy.voiceActivity ? (
          <p role="status" className="media-hint">
            {t("ptt.onlyHere")}
          </p>
        ) : null}
      </SettingRow>
      {policy.input === "ptt" && (
        <SettingRow label={t("ptt.key")}>
          <p className="media-row-text">
            {key ? <kbd>{key.text}</kbd> : t("shortcuts.none")}
          </p>
          <p role="status" className="media-hint">
            {key ? t("ptt.keyHint") : t("ptt.noKeyHint")}
          </p>
          <p className="settings-hint">
            <Link
              to="/settings/$area"
              params={{ area: "shortcuts" }}
              className="settings-link"
            >
              {t("ptt.keyLink")}
            </Link>
          </p>
        </SettingRow>
      )}
      {policy.input === "ptt" && (
        <SettingRow label={t("ptt.releaseDelay")} htmlFor="ptt-release-delay">
          <Slider
            id="ptt-release-delay"
            min={0}
            max={PTT_RELEASE_DELAY_MAX}
            step={50}
            value={releaseDelay}
            suffix={`${releaseDelay} ms`}
            onChange={(value) => patch({ pttReleaseDelay: value })}
            hint={t("ptt.releaseDelayHint")}
          />
        </SettingRow>
      )}
    </>
  );
}
