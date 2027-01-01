// The bar at the bottom of a voice channel's page before joining, where the
// call bar will be: "Beitreten", the microphone and headset the call starts
// with, and the quick settings; or why the user cannot join.

import {
  HeadsetIcon,
  HeadsetOffIcon,
  MicIcon,
  MicOffIcon,
  SpeakerIcon,
} from "../components/Icons.tsx";
import { Button } from "../components/ui/Button.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { useT } from "../i18n/catalog.ts";
import { voice as texts } from "../i18n/catalogs/voice.ts";
import type { ServerDetail } from "../servers/types.ts";
import { QuickCallSettingsButton } from "./QuickCallSettings.tsx";
import { toggleDeafen, toggleStartMute, useVoice } from "./session.ts";
import { useMediaSettings } from "./settings.ts";
import {
  callInAfkChannel,
  channelTalk,
  micLockHint,
  voicePolicy,
} from "./voicePolicy.ts";

export function JoinBar({
  server,
  channelId,
  onJoin,
  reason,
  toggles,
}: {
  server: ServerDetail;
  channelId: string;
  /** Null: joining is not possible, and `reason` says why. */
  onJoin: (() => void) | null;
  reason: string | null;
  /** The microphone and headset, also for a role that only would join. */
  toggles: boolean;
}) {
  const t = useT(texts);
  // In a call elsewhere, "Beitreten" leaves that one.
  const left = useVoice((s) =>
    s.status === "joined" ? (s.channelName ?? "") : null,
  );
  return (
    <div className="voice-join-bar">
      {onJoin && left !== null ? (
        <p>
          {left
            ? t("room.switchNote", { channel: left })
            : t("room.switchNoteUnnamed")}
        </p>
      ) : null}
      {onJoin ? (
        <Button
          variant="primary"
          size="lg"
          icon={<SpeakerIcon size={18} />}
          onClick={onJoin}
          className="voice-join"
        >
          {left === null ? t("room.join") : t("room.switchHere")}
        </Button>
      ) : (
        <p>{reason}</p>
      )}
      {toggles ? (
        <JoinAudioToggles server={server} channelId={channelId} />
      ) : null}
      <QuickCallSettingsButton />
    </div>
  );
}

/** Beside "Beitreten" (GEL-114): the microphone and headset the call starts
 * with, as this device keeps them; in a call elsewhere, that call's, which a
 * switch keeps, except the AFK channel's mute (GEL-198). The call bar's names, icons and rule. Where the server
 * (GEL-84) or the channel (GEL-92) lets the user only listen, the
 * microphone shows muted and locked, as both do while a moderator muted or
 * deafened the user in the call (GEL-145). */
function JoinAudioToggles({
  server,
  channelId,
}: {
  server: ServerDetail;
  channelId: string;
}) {
  const t = useT(texts);
  const chosen = useMediaSettings((s) => s.voiceInput);
  const policy = voicePolicy(server, chosen, channelTalk(server, channelId));
  const joined = useVoice((s) => s.status === "joined");
  const modMuted = useVoice((s) => s.modMuted) && joined;
  const modDeafened = useVoice((s) => s.modDeafened) && joined;
  const testMuted = useVoice((s) => s.testMuted) && joined;
  const mayspeak = policy.speak && !modMuted && !testMuted;
  const lockHint = micLockHint(policy, modMuted);
  const callMuted = useVoice((s) => s.muted || s.deafened);
  const callDeafened = useVoice((s) => s.deafened);
  const keptMuted = useMediaSettings((s) => s.joinMuted || s.joinDeafened);
  const keptDeafened = useMediaSettings((s) => s.joinDeafened);
  const inAfk = useVoice(callInAfkChannel);
  const micOff = joined && !inAfk ? callMuted : keptMuted;
  const deafened = joined ? callDeafened : keptDeafened;
  return (
    <>
      {mayspeak ? (
        <IconButton
          variant="ghost"
          label={t("controls.mute")}
          pressed={micOff}
          title={t(micOff ? "controls.unmute" : "controls.mute")}
          icon={micOff ? <MicOffIcon size={18} /> : <MicIcon size={18} />}
          onClick={() => toggleStartMute()}
          className="voice-join-toggle"
        />
      ) : (
        <IconButton
          variant="ghost"
          label={t("controls.mute")}
          pressed
          aria-disabled="true"
          aria-description={lockHint}
          title={lockHint}
          icon={<MicOffIcon size={18} />}
          className="voice-join-toggle"
        />
      )}
      {modDeafened ? (
        <IconButton
          variant="ghost"
          label={t("controls.deafen")}
          pressed
          aria-disabled="true"
          aria-description={t("moderation.deafened")}
          title={t("moderation.deafened")}
          icon={<HeadsetOffIcon size={18} />}
          className="voice-join-toggle"
        />
      ) : (
        <IconButton
          variant="ghost"
          label={t("controls.deafen")}
          pressed={deafened}
          title={t(deafened ? "controls.undeafen" : "controls.deafen")}
          icon={
            deafened ? <HeadsetOffIcon size={18} /> : <HeadsetIcon size={18} />
          }
          onClick={() => toggleDeafen()}
          className="voice-join-toggle"
        />
      )}
    </>
  );
}
