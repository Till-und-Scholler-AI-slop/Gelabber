import { useId, type CSSProperties } from "react";
import { useT } from "../i18n/catalog.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import {
  PLAYBACK_SLIDER_MAX,
  playbackSliderFill,
  playbackSliderPosition,
  playbackSliderVolume,
} from "../voice/settings.ts";
import {
  userVolumeOf,
  useUserVolumes,
  type UserVolume,
} from "../voice/userVolume.ts";
import { SpeakerOffIcon } from "./Icons.tsx";

/** One participant's playback volume and local mute, for this client only. */
export function UserVolumeControl({
  userId,
  name,
}: {
  userId: string;
  name: string;
}) {
  const level = useUserVolumes((s) => userVolumeOf(userId, s.users));
  return <UserVolumeView userId={userId} name={name} level={level} />;
}

/** The control for a given level; the store's actions change it. */
export function UserVolumeView({
  userId,
  name,
  level,
}: {
  userId: string;
  name: string;
  level: UserVolume;
}) {
  const t = useT(voice);
  const id = useId();
  const percent = t("percent", { percent: Math.round(level.volume * 100) });
  const { setVolume, setMuted, reset } = useUserVolumes.getState();
  const changed = level.volume !== 1 || level.muted || level.cameraHidden;
  return (
    <section
      className="user-volume"
      aria-label={t("userVolume.sectionLabel", { name })}
    >
      <div className="user-volume__row">
        <label htmlFor={`${id}-volume`}>{t("userVolume.volume")}</label>
        <output htmlFor={`${id}-volume`}>{percent}</output>
      </div>
      <input
        id={`${id}-volume`}
        type="range"
        min={0}
        max={PLAYBACK_SLIDER_MAX}
        step={1}
        value={playbackSliderPosition(level.volume)}
        style={
          {
            "--lr-range-value": playbackSliderFill(level.volume),
          } as CSSProperties
        }
        aria-valuetext={percent}
        disabled={level.muted}
        onChange={(event) =>
          setVolume(userId, playbackSliderVolume(Number(event.target.value)))
        }
        className="lr-range"
      />
      <div className="user-volume__row">
        <label className="user-volume__mute">
          <input
            type="checkbox"
            checked={level.muted}
            onChange={(event) => setMuted(userId, event.target.checked)}
          />
          {t("userVolume.muteLocally")}
        </label>
        <button
          type="button"
          className="user-volume__reset"
          disabled={!changed}
          onClick={() => reset(userId)}
        >
          {t("userVolume.reset")}
        </button>
      </div>
      <p className="user-volume__hint">{t("userVolume.hint")}</p>
    </section>
  );
}

/** A small marker for a participant this client has muted. */
export function LocallyMutedIcon({ userId }: { userId: string }) {
  const muted = useUserVolumes((s) => userVolumeOf(userId, s.users).muted);
  return muted ? <LocallyMutedMark /> : null;
}

export function LocallyMutedMark() {
  const t = useT(voice);
  return (
    <span className="user-volume-muted" title={t("userVolume.locallyMuted")}>
      <SpeakerOffIcon size={16} />
      <span className="sr-only">{t("userVolume.locallyMuted")}</span>
    </span>
  );
}
