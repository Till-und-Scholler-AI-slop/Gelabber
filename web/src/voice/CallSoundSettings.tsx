// Settings › Benachrichtigungen › Signaltöne: the main switch, the volume,
// and the groups of call sounds, each with a switch and a button that plays
// its sounds one after the other.

import { PlayIcon } from "../components/Icons.tsx";
import {
  SettingRow,
  SettingsGroup,
  SliderRow,
  SwitchRow,
} from "../components/SettingsRows.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { Switch } from "../components/ui/Switch.tsx";
import { useT } from "../i18n/catalog.ts";
import { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";
import { CALL_SOUND_GROUPS } from "./callSoundGroups.ts";
import { previewCallSoundGroup } from "./callSounds.ts";
import { useMediaSettings } from "./settings.ts";

export function CallSoundSettings() {
  const t = useT(voiceSettings);
  const settings = useMediaSettings();
  const groups = settings.callSoundGroups;
  const silent = settings.callSoundVolume === 0 || settings.outputVolume === 0;
  return (
    <SettingsGroup>
      <SwitchRow
        id="call-sounds"
        setting="call-sounds"
        label={t("output.callSounds")}
        checked={settings.callSounds}
        onChange={(callSounds) => settings.patch({ callSounds })}
      />
      <SliderRow
        id="call-sound-volume"
        setting="volume"
        label={t("output.callSoundVolume")}
        max={1}
        step={0.05}
        value={settings.callSoundVolume}
        shown={t("percent", {
          percent: Math.round(settings.callSoundVolume * 100),
        })}
        disabled={!settings.callSounds}
        onChange={(callSoundVolume) => settings.patch({ callSoundVolume })}
      />
      {CALL_SOUND_GROUPS.map((group) => {
        const id = `call-sounds-${group}`;
        const name = t(`callSounds.${group}`);
        return (
          <SettingRow key={group} label={name} htmlFor={id}>
            <IconButton
              size="sm"
              label={t("callSounds.play", { sound: name })}
              icon={<PlayIcon size={16} />}
              disabled={silent}
              onClick={() => previewCallSoundGroup(group)}
            />
            <Switch
              id={id}
              checked={groups[group]}
              disabled={!settings.callSounds}
              onChange={(event) =>
                settings.patch({
                  callSoundGroups: { ...groups, [group]: event.target.checked },
                })
              }
            />
          </SettingRow>
        );
      })}
    </SettingsGroup>
  );
}
