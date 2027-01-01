import type { ReactNode } from "react";

import { useT } from "../i18n/catalog.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import {
  userVolumeOf,
  useUserVolumes,
  type UserVolume,
} from "../voice/userVolume.ts";
import { SpeakerOffIcon } from "./Icons.tsx";
import { VolumeLine } from "./VolumeLine.tsx";

type UserVolumeProps = {
  userId: string;
  name: string;
  /** Their picture and name in front, in a list of several. */
  lead?: ReactNode;
  disabled?: boolean;
};

/** One participant's playback volume and local mute, for this client only. */
export function UserVolumeControl(props: UserVolumeProps) {
  const level = useUserVolumes((s) => userVolumeOf(props.userId, s.users));
  return <UserVolumeView {...props} level={level} />;
}

/** The control for a given level; the store's actions change it. */
export function UserVolumeView({
  userId,
  name,
  lead,
  disabled,
  level,
}: UserVolumeProps & { level: UserVolume }) {
  const t = useT(voice);
  const { setVolume, setMuted } = useUserVolumes.getState();
  return (
    <VolumeLine
      label={t("userVolume.sectionLabel", { name })}
      lead={lead}
      volume={level.volume}
      muted={level.muted}
      disabled={disabled}
      onVolume={(volume) => setVolume(userId, volume)}
      mute={{
        label: t("userVolume.muteOne", { name }),
        onChange: (muted) => setMuted(userId, muted),
      }}
    />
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
