// The sound of one watched Live (GEL-215): the speaker on its picture, the
// volume in the fullscreen strip, and "Ton" in the picture's menu
// (LiveViewMenu.tsx). "Live-Ton" in the settings stays the level and the
// mute of all Lives (liveVolume.ts).

import { useId, type CSSProperties } from "react";

import { SpeakerIcon, SpeakerOffIcon } from "../components/Icons.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { Switch } from "../components/ui/Switch.tsx";
import { useT } from "../i18n/catalog.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import { liveVolumeOf, MAX_LIVE_VOLUME, useLiveVolumes } from "./liveVolume.ts";
import { useVoice } from "./session.ts";
import {
  PLAYBACK_SLIDER_MAX,
  playbackSliderPosition,
  playbackSliderVolume,
  useMediaSettings,
} from "./settings.ts";

/** `owner`'s Live as it plays here. `off` also while "Live-Ton" is muted
 * for all Lives; `toggle` then brings that back, as its `title` says. */
function useLiveSound(owner: string) {
  const t = useT(voice);
  const live = useLiveVolumes((s) => liveVolumeOf(owner, s.lives));
  const allMuted = useMediaSettings((s) => s.sourceAudioMuted);
  const { setMuted } = useLiveVolumes.getState();
  return {
    live,
    allMuted,
    off: live.muted || allMuted,
    title: allMuted
      ? t("liveSound.allOn")
      : live.muted
        ? t("liveSound.on")
        : t("liveSound.off"),
    toggle: () => {
      if (allMuted)
        useMediaSettings.getState().patch({ sourceAudioMuted: false });
      setMuted(owner, !allMuted && !live.muted);
    },
  };
}

/** The speaker on the picture: this Live's sound off and on. */
export function LiveSoundAction({ owner }: { owner: string }) {
  const t = useT(voice);
  const { off, title, toggle } = useLiveSound(owner);
  return (
    <IconButton
      size="sm"
      label={t("liveSound.off")}
      title={title}
      pressed={off}
      icon={off ? <SpeakerOffIcon size={16} /> : <SpeakerIcon size={16} />}
      onClick={toggle}
      className="voice-video-action voice-live-sound-action"
    />
  );
}

/** "Ton" in the picture's menu. */
export function LiveSoundSettings({ owner }: { owner: string }) {
  const t = useT(voice);
  const id = useId();
  const deafened = useVoice((s) => s.deafened);
  const { live, allMuted } = useLiveSound(owner);
  const { setVolume, setMuted } = useLiveVolumes.getState();
  const level = Math.round(live.volume * 100);
  const percent = t("percent", { percent: level });
  return (
    <>
      <div className="voice-quick-volume">
        <label htmlFor={id}>{t("liveSound.volume")}</label>
        <output htmlFor={id}>{percent}</output>
        <input
          id={id}
          type="range"
          min={0}
          max={MAX_LIVE_VOLUME * 100}
          value={level}
          aria-valuetext={percent}
          disabled={live.muted || deafened}
          style={rangeFill(level, MAX_LIVE_VOLUME * 100)}
          onChange={(event) =>
            setVolume(owner, Number(event.target.value) / 100)
          }
          className="lr-range"
        />
      </div>
      <Switch
        label={t("liveSound.off")}
        checked={live.muted}
        onChange={(event) => setMuted(owner, event.target.checked)}
      />
      {allMuted ? (
        <p className="voice-quick-note">{t("liveSound.allMuted")}</p>
      ) : null}
    </>
  );
}

/** The strip's volume over one picture: that Live's own. */
export function LiveStripVolume({ owner }: { owner: string }) {
  const t = useT(voice);
  const { live, off, title, toggle } = useLiveSound(owner);
  const { setVolume } = useLiveVolumes.getState();
  return (
    <StripVolume
      muteLabel={t("liveSound.off")}
      muteTitle={title}
      muted={off}
      onToggle={toggle}
      label={t("liveSound.volumeOne")}
      volume={live.volume}
      position={Math.round(live.volume * 100)}
      max={MAX_LIVE_VOLUME * 100}
      onMove={(position) => setVolume(owner, position / 100)}
    />
  );
}

/** The strip's volume over the whole stage: "Live-Ton", for all Lives. */
export function AllLivesStripVolume() {
  const t = useT(voice);
  const volume = useMediaSettings((s) => s.sourceAudioVolume);
  const muted = useMediaSettings((s) => s.sourceAudioMuted);
  const patch = useMediaSettings((s) => s.patch);
  return (
    <StripVolume
      muteLabel={t("tile.muteLiveSound")}
      muteTitle={muted ? t("tile.unmuteLiveSound") : t("tile.muteLiveSound")}
      muted={muted}
      onToggle={() => patch({ sourceAudioMuted: !muted })}
      label={t("tile.liveSoundVolume")}
      volume={volume}
      position={playbackSliderPosition(volume)}
      max={PLAYBACK_SLIDER_MAX}
      onMove={(position) =>
        patch({ sourceAudioVolume: playbackSliderVolume(position) })
      }
    />
  );
}

function StripVolume({
  muteLabel,
  muteTitle,
  muted,
  onToggle,
  label,
  volume,
  position,
  max,
  onMove,
}: {
  muteLabel: string;
  muteTitle: string;
  muted: boolean;
  onToggle: () => void;
  label: string;
  volume: number;
  /** Where `volume` sits on a slider from 0 to `max`. */
  position: number;
  max: number;
  onMove: (position: number) => void;
}) {
  const t = useT(voice);
  const deafened = useVoice((s) => s.deafened);
  return (
    <div className="voice-watch-strip-group voice-watch-volume">
      <button
        type="button"
        aria-pressed={muted}
        aria-label={muteLabel}
        title={muteTitle}
        className={`voice-control voice-control-compact${muted ? " is-off" : ""}`}
        onClick={onToggle}
      >
        {muted ? <SpeakerOffIcon size={17} /> : <SpeakerIcon size={17} />}
      </button>
      <input
        type="range"
        min={0}
        max={max}
        value={position}
        style={rangeFill(position, max)}
        aria-label={label}
        aria-valuetext={t("percent", { percent: Math.round(volume * 100) })}
        disabled={muted || deafened}
        onChange={(event) => onMove(Number(event.target.value))}
        className="lr-range"
      />
    </div>
  );
}

/** The filled share of an `.lr-range`. */
const rangeFill = (position: number, max: number) =>
  ({ "--lr-range-value": `${(position * 100) / max}%` }) as CSSProperties;
