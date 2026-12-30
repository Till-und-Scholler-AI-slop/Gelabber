import { useId } from "react";

import { dialogFocusWhen } from "../components/dialogFocus.ts";
import { Select } from "../components/ui/Select.tsx";
import { useT } from "../i18n/catalog.ts";
import { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";
import { canChooseSpeaker } from "./capabilities.ts";
import { deviceChoices, useMediaDevices } from "./devices.ts";
import { useMediaSettings } from "./settings.ts";

/** The speaker, where the browser lets Gelabber choose it; nothing
 * elsewhere, as on an iPhone. */
export function SpeakerField({
  focus = false,
  bare = false,
}: {
  focus?: boolean;
  /** Without its word above: where the menu says what it is. */
  bare?: boolean;
}) {
  const t = useT(voiceSettings);
  const id = useId();
  const chosen = useMediaSettings((s) => s.audioOutputId);
  const patch = useMediaSettings((s) => s.patch);
  const { devices } = useMediaDevices();
  if (!canChooseSpeaker()) return null;
  const speaker = deviceChoices(devices.audiooutput, chosen);
  return (
    <div className="voice-quick-field">
      {bare ? null : <label htmlFor={id}>{t("output.speaker")}</label>}
      <Select
        id={id}
        aria-label={bare ? t("output.speaker") : undefined}
        {...dialogFocusWhen(focus)}
        value={speaker.value}
        onChange={(event) => patch({ audioOutputId: event.target.value })}
      >
        {speaker.options.map((option) => (
          <option key={option.id} value={option.id}>
            {option.label}
          </option>
        ))}
      </Select>
    </div>
  );
}
