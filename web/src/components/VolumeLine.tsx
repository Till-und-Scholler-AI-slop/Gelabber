import { useId, type CSSProperties, type ReactNode } from "react";

import { useT } from "../i18n/catalog.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import {
  PLAYBACK_SLIDER_MAX,
  playbackSliderPosition,
  playbackSliderVolume,
} from "../voice/settings.ts";
import { SpeakerIcon, SpeakerOffIcon } from "./Icons.tsx";
import { IconButton } from "./ui/IconButton.tsx";
import "./volumeLine.css";

/** One volume as one line: who, slider, percent, speaker button. A double
 * click on the slider goes back to 100 %. */
export function VolumeLine({
  label,
  lead,
  volume,
  max,
  muted = false,
  disabled = false,
  onVolume,
  mute,
}: {
  /** Names the slider. */
  label: string;
  /** The picture and name in front, already said by `label`. */
  lead?: ReactNode;
  volume: number;
  /** Set, the slider runs evenly up to it; else as a playback volume does,
   * with 100 % in the middle and 400 % at the end. */
  max?: number;
  muted?: boolean;
  /** Nothing is heard anyway, as while deafened. */
  disabled?: boolean;
  onVolume: (volume: number) => void;
  /** The speaker button: what it is called, and what a press does. */
  mute?: { label: string; onChange: (muted: boolean) => void };
}) {
  const t = useT(voice);
  const id = useId();
  const steps = max === undefined ? PLAYBACK_SLIDER_MAX : max * 100;
  const position =
    max === undefined
      ? playbackSliderPosition(volume)
      : Math.round(volume * 100);
  const percent = t("percent", { percent: Math.round(volume * 100) });
  return (
    <div className="volume-line">
      {lead ? (
        <span className="volume-line__lead" aria-hidden="true">
          {lead}
        </span>
      ) : null}
      <input
        id={id}
        type="range"
        min={0}
        max={steps}
        step={1}
        value={position}
        aria-label={label}
        aria-valuetext={percent}
        disabled={muted || disabled}
        style={
          {
            "--lr-range-value": `${(position * 100) / steps}%`,
          } as CSSProperties
        }
        onChange={(event) => {
          const next = Number(event.target.value);
          onVolume(max === undefined ? playbackSliderVolume(next) : next / 100);
        }}
        onDoubleClick={() => onVolume(1)}
        className="lr-range"
      />
      <output htmlFor={id}>{percent}</output>
      {mute ? (
        <IconButton
          size="xs"
          label={mute.label}
          pressed={muted}
          icon={
            muted ? <SpeakerOffIcon size={16} /> : <SpeakerIcon size={16} />
          }
          onClick={() => mute.onChange(!muted)}
        />
      ) : (
        <span className="volume-line__spare" />
      )}
    </div>
  );
}
