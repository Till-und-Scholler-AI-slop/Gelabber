import { useRef, useState } from "react";

import { Avatar } from "../components/Avatar.tsx";
import {
  ChevronIcon,
  HangUpIcon,
  HeadsetOffIcon,
  MicOffIcon,
} from "../components/Icons.tsx";
import { useTooltip } from "../components/ui/Tooltip.tsx";
import { Popover } from "../components/ui/Popover.tsx";
import { useMediaQuery } from "../components/useMediaQuery.ts";
import { HoldToTalk, VoiceAudioToggles } from "../components/VoiceControls.tsx";
import { useT } from "../i18n/catalog.ts";
import { voice as texts } from "../i18n/catalogs/voice.ts";
import type { ServerDetail } from "../servers/types.ts";
import { useCallPeople } from "./callPeople.ts";
import { usePushToTalk } from "./pushToTalk.ts";
import { leaveVoice } from "./session.ts";
import { SpeakerField } from "./SpeakerField.tsx";
import { useVoice } from "./voiceStore.ts";

/** A phone, upright or on its side; not a tablet. */
const PHONE =
  "(pointer: coarse) and (max-width: 639px), (pointer: coarse) and (max-height: 500px)";

/** The call bar's way to the call view on a phone (GEL-350): a sheet with
 * who speaks and large controls. It opens only on a press. */
export function CallScreenButton(props: CallProps) {
  const t = useT(texts);
  const phone = useMediaQuery(PHONE);
  const joined = useVoice((s) => s.status === "joined");
  const channelName = useVoice((s) => s.channelName);
  const [wanted, setWanted] = useState(false);
  const anchor = useRef<HTMLButtonElement>(null);
  // The next call does not open with what this one left open.
  if (wanted && !joined) setWanted(false);
  const open = wanted && joined;
  const tip = useTooltip({ label: t("callView.open"), disabled: open });
  if (!phone) return null;
  return (
    <span className="voice-call-view-spare">
      <button
        {...tip.trigger}
        ref={anchor}
        type="button"
        className="voice-control voice-control-compact voice-call-view-open"
        aria-label={t("callView.open")}
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => setWanted(true)}
      >
        <ChevronIcon size={18} className="voice-control-caret" />
      </button>
      {tip.tooltip}
      <Popover
        open={open}
        onClose={() => setWanted(false)}
        anchor={anchor}
        label={channelName ?? t("call.voiceChannel")}
        placement="top-end"
        className="voice-call-view"
      >
        <CallScreen {...props} />
      </Popover>
    </span>
  );
}

type CallProps = {
  server: ServerDetail | undefined;
  serverId: string;
  channelId: string;
};

function CallScreen({ server, serverId, channelId }: CallProps) {
  const t = useT(texts);
  const pushToTalk = usePushToTalk((s) => s.active);
  const people = useCallPeople(server, serverId, channelId);
  const speakers = people.filter((person) => person.speaking);
  return (
    <>
      <p className="voice-call-view-speaking">
        {speakers.length > 0
          ? t("callView.speaking", {
              names: speakers.map((person) => person.name).join(", "),
            })
          : t("callView.quiet")}
      </p>
      <ul>
        {people.map((person) => (
          <li key={person.id} className="voice-call-person">
            <Avatar
              id={person.id}
              name={person.initials}
              url={person.url}
              decorative
              className={person.speaking ? "is-speaking" : ""}
            />
            <strong>
              {person.own
                ? t("people.you", { name: person.name })
                : person.name}
            </strong>
            {person.deafened ? (
              <span role="img" aria-label={t("participant.deafened")}>
                <HeadsetOffIcon size={17} />
              </span>
            ) : person.muted ? (
              <span role="img" aria-label={t("participant.muted")}>
                <MicOffIcon size={17} />
              </span>
            ) : null}
          </li>
        ))}
      </ul>
      <SpeakerField />
      {pushToTalk ? <HoldToTalk /> : null}
      <div className="voice-call-view-controls">
        <VoiceAudioToggles />
        <button
          type="button"
          onClick={() => leaveVoice()}
          aria-label={t("call.leave")}
          className="voice-control voice-control-compact voice-control-leave"
        >
          <HangUpIcon size={18} />
        </button>
      </div>
    </>
  );
}
