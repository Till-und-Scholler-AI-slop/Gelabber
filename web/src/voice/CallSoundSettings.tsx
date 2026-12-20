// "Signaltöne" in the audio settings: the main switch, the volume, and the
// groups of call sounds, each with a switch and a play button per sound.

import { Link } from "@tanstack/react-router";

import { PlayIcon } from "../components/Icons.tsx";
import { Button } from "../components/ui/Button.tsx";
import { Switch } from "../components/ui/Switch.tsx";
import { useT } from "../i18n/catalog.ts";
import { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";
import { CALL_SOUND_GROUPS, soundsOf } from "./callSoundGroups.ts";
import { previewCallSound } from "./callSounds.ts";
import { canChooseSpeaker } from "./capabilities.ts";
import { useMediaSettings } from "./settings.ts";
import { SettingRow, Slider, SwitchLine } from "./settingsLayout.tsx";

export function CallSoundSettings() {
  const t = useT(voiceSettings);
  const settings = useMediaSettings();
  const groups = settings.callSoundGroups;
  const silent = settings.callSoundVolume === 0 || settings.outputVolume === 0;
  return (
    <SettingRow label={t("output.callSounds")} htmlFor="call-sounds">
      <SwitchLine
        id="call-sounds"
        checked={settings.callSounds}
        onChange={(callSounds) => settings.patch({ callSounds })}
      >
        {t("output.callSoundsHint")}
      </SwitchLine>
      <div className="media-field">
        <label htmlFor="call-sound-volume">{t("output.callSoundVolume")}</label>
        <Slider
          id="call-sound-volume"
          min={0}
          max={1}
          step={0.05}
          value={settings.callSoundVolume}
          suffix={t("percent", {
            percent: Math.round(settings.callSoundVolume * 100),
          })}
          disabled={!settings.callSounds}
          onChange={(callSoundVolume) => settings.patch({ callSoundVolume })}
          hint={
            canChooseSpeaker()
              ? t("output.callSoundVolumeSpeakerHint")
              : t("output.callSoundVolumeHint")
          }
        />
      </div>
      {CALL_SOUND_GROUPS.map((group) => (
        <div key={group}>
          <Switch
            id={`call-sounds-${group}`}
            label={t(`callSounds.${group}`)}
            checked={groups[group]}
            disabled={!settings.callSounds}
            onChange={(event) =>
              settings.patch({
                callSoundGroups: { ...groups, [group]: event.target.checked },
              })
            }
          />
          <div className="media-sounds">
            {soundsOf(group).map((sound) => {
              const name = t(`callSounds.${sound}`);
              return (
                <Button
                  key={sound}
                  size="sm"
                  icon={<PlayIcon size={16} />}
                  aria-label={t("callSounds.play", { sound: name })}
                  disabled={silent}
                  onClick={() => previewCallSound(sound)}
                >
                  {name}
                </Button>
              );
            })}
          </div>
        </div>
      ))}
      {/* The message sound is chosen with the notifications (GEL-247). */}
      <p className="settings-hint">
        <Link
          to="/settings/$area"
          params={{ area: "notifications" }}
          className="settings-link"
        >
          {t("output.messageSoundLink")}
        </Link>
      </p>
    </SettingRow>
  );
}
