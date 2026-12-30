// The mixer behind the call bar's headset: the one place for every volume of
// the call. The speaker, "Alle", then each Live that plays here and each
// person, a line for each.

import { useRef } from "react";

import { Avatar } from "../components/Avatar.tsx";
import { ScreenIcon } from "../components/Icons.tsx";
import { dialogFocusWhen } from "../components/dialogFocus.ts";
import { UserVolumeControl } from "../components/UserVolumeControl.tsx";
import { VolumeLine } from "../components/VolumeLine.tsx";
import { useT } from "../i18n/catalog.ts";
import { voice as texts } from "../i18n/catalogs/voice.ts";
import type { ServerDetail } from "../servers/types.ts";
import { CallMenuItem } from "./callMenu.tsx";
import { useCallPeople } from "./callPeople.ts";
import { showFloatingLive, useFloatingLive } from "./floatingLive.ts";
import { liveVolumeOf, MAX_LIVE_VOLUME, useLiveVolumes } from "./liveVolume.ts";
import { useVoice } from "./session.ts";
import { clampPlaybackVolume, useMediaSettings } from "./settings.ts";
import { SpeakerField } from "./SpeakerField.tsx";

export function Mixer({
  server,
  focusField,
  onClose,
}: {
  server: ServerDetail | undefined;
  /** Opened from the keyboard: the first field takes the focus. */
  focusField: boolean;
  onClose: () => void;
}) {
  const t = useT(texts);
  const serverId = useVoice((s) => s.serverId) ?? "";
  const channelId = useVoice((s) => s.channelId) ?? "";
  const people = useCallPeople(server, serverId, channelId).filter(
    (person) => !person.own,
  );
  const watched = useVoice((s) => s.sourceSubscriptions);
  const deafened = useVoice((s) => s.deafened);
  const lives = people.filter((person) => watched[person.id]?.s);
  return (
    <div
      className="voice-mixer"
      tabIndex={-1}
      {...dialogFocusWhen(!focusField)}
    >
      <SpeakerField focus={focusField} bare />
      <Everyone disabled={deafened} />
      {people.length > 0 ? <hr className="ui-rule" /> : null}
      {lives.map((person) => (
        <LiveLine key={`${person.id}-s`} person={person} disabled={deafened} />
      ))}
      {people.map((person) => (
        <UserVolumeControl
          key={person.id}
          userId={person.id}
          name={person.name}
          disabled={deafened}
          lead={<Lead person={person} />}
        />
      ))}
      {deafened ? <p className="media-hint">{t("mixer.deafened")}</p> : null}
      <ShowFloatingLive onShow={onClose} />
    </div>
  );
}

type Person = ReturnType<typeof useCallPeople>[number];

function Lead({
  person,
  name = person.name,
}: {
  person: Person;
  name?: string;
}) {
  return (
    <>
      <Avatar
        id={person.id}
        name={person.initials}
        url={person.url}
        decorative
        className={person.speaking ? "is-speaking" : ""}
      />
      <span>{name}</span>
    </>
  );
}

/** Voices and Lives together. They keep their balance: how much louder one
 * is than the other stays as it was when the slider was taken. */
function Everyone({ disabled }: { disabled: boolean }) {
  const t = useT(texts);
  const voices = useMediaSettings((s) => s.outputVolume);
  const patch = useMediaSettings((s) => s.patch);
  const balance = useRef(1);
  return (
    <VolumeLine
      label={t("mixer.volume", { name: t("mixer.all") })}
      lead={<span>{t("mixer.all")}</span>}
      volume={voices}
      disabled={disabled}
      onVolume={(next) => {
        const now = useMediaSettings.getState();
        // Down at zero nothing is left to tell the balance from.
        if (now.outputVolume > 0)
          balance.current = now.sourceAudioVolume / now.outputVolume;
        patch({
          outputVolume: next,
          sourceAudioVolume: clampPlaybackVolume(next * balance.current),
        });
      }}
    />
  );
}

function LiveLine({ person, disabled }: { person: Person; disabled: boolean }) {
  const t = useT(texts);
  const live = useLiveVolumes((s) => liveVolumeOf(person.id, s.lives));
  const allMuted = useMediaSettings((s) => s.sourceAudioMuted);
  const { setVolume, setMuted } = useLiveVolumes.getState();
  const name = t("mixer.live", { name: person.name });
  return (
    <VolumeLine
      label={t("mixer.volume", { name })}
      lead={<Lead person={person} name={name} />}
      volume={live.volume}
      max={MAX_LIVE_VOLUME}
      muted={live.muted || allMuted}
      disabled={disabled}
      onVolume={(volume) => setVolume(person.id, volume)}
      mute={{
        label: t("userVolume.muteOne", { name }),
        onChange: (muted) => {
          if (!muted && allMuted)
            useMediaSettings.getState().patch({ sourceAudioMuted: false });
          setMuted(person.id, muted);
        },
      }}
    />
  );
}

/** While the viewer hid a watched Live's floating view: the way back,
 * next to that Live's sound (floatingLive.ts). */
function ShowFloatingLive({ onShow }: { onShow: () => void }) {
  const t = useT(texts);
  const hidden = useFloatingLive((s) => s.hidden);
  const floats = useMediaSettings((s) => s.liveFloat);
  if (hidden === null || !floats) return null;
  return (
    <>
      <hr className="ui-rule" />
      <CallMenuItem
        plain
        icon={<ScreenIcon size={16} />}
        label={t("float.show")}
        onSelect={() => {
          onShow();
          showFloatingLive();
        }}
      />
    </>
  );
}
