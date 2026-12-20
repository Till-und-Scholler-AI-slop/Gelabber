// What a server lets the user do in its voice channels (GEL-84), decided in
// one place: the session holds the call to it, the controls show it.
// `speak` lets the microphone be captured and sent, `camera` the camera;
// without `voice_activity` the microphone opens only by push-to-talk there,
// whatever the user chose, and the choice itself stays as it was. A voice
// channel may let only some roles speak (GEL-92): `speak` then needs one of
// them too.

import { useSyncExternalStore } from "react";

import { queryClient, queryScopeUser } from "../queryClient.ts";
import { scopeGeneration } from "../auth/scope.ts";
import { translate } from "../i18n/catalog.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import { can } from "../servers/permissions.ts";
import { readServer, serverKeys } from "../servers/queries.ts";
import { TALKS, onlyRolesNote, talksIn, type Talk } from "../servers/roles.ts";
import type {
  ChannelAudioQuality,
  Server,
  ServerDetail,
} from "../servers/types.ts";
import type { VoiceInputMode } from "./pushToTalk.ts";
import { audioBitrate, useMediaSettings } from "./settings.ts";
import { useVoice } from "./voiceStore.ts";

type Membership = Pick<Server, "role" | "permissions">;

/** The answer for the AFK channel: no role lets anybody speak there. */
const AFK: Talk = { talks: false, roles: [] };

export type VoicePolicy = {
  /** The microphone may be captured and sent: `speak`, and the call's
   * channel lets the user speak. */
  speak: boolean;
  /** The server lets the user speak, the channel only these roles (GEL-92),
   * for the lock's hint; null where the channel is not why. */
  speakers: string[] | null;
  /** The call's channel is the server's AFK channel, where nobody speaks
   * (GEL-198), for the lock's hint. */
  afk: boolean;
  /** The camera may be turned on (`camera`). */
  camera: boolean;
  /** The server lets the microphone open by voice activity
   * (`voice_activity`). */
  voiceActivity: boolean;
  /** How the microphone opens here: the user's choice, push-to-talk where
   * voice activity is not allowed. */
  input: VoiceInputMode;
};

/** The policy of `server` for a user who chose `chosen` and `talk`s in the
 * call's channel or not. A server not known (yet) allows everything, as
 * before these flags: its API and media server refuse what it does not
 * allow, and the policy follows once it is read. */
export function voicePolicy(
  server: Membership | undefined,
  chosen: VoiceInputMode,
  talk: Talk = TALKS,
): VoicePolicy {
  const voiceActivity = !server || can(server, "voice_activity");
  const flag = !server || can(server, "speak");
  return {
    speak: flag && talk.talks,
    speakers: flag && !talk.talks && talk !== AFK ? talk.roles : null,
    afk: talk === AFK,
    camera: !server || can(server, "camera"),
    voiceActivity,
    input: voiceActivity ? chosen : "ptt",
  };
}

/** The signed-in user's membership of `serverId` as the cache holds it: the
 * server's detail, else its entry in the list. */
export function knownMembership(
  serverId: string | null,
): Server | ServerDetail | undefined {
  const userId = queryScopeUser();
  if (!serverId || !userId) return undefined;
  return (
    readServer(queryClient, userId, serverId) ??
    queryClient
      .getQueryData<Server[]>(serverKeys.list(userId, scopeGeneration()))
      ?.find((server) => server.id === serverId)
  );
}

/** Whether `channelId` is where `server` moves idle members (GEL-198). */
export function isAfkChannel(
  server: Pick<Server, "afk_channel_id"> | undefined,
  channelId: string | null,
): boolean {
  return Boolean(channelId) && server?.afk_channel_id === channelId;
}

/** Whether the signed-in user speaks in `channelId` of `server`, as far as
 * the cache knows: only a server's detail holds its channels and members.
 * In the AFK channel nobody does, the owner included. */
export function channelTalk(
  server: Server | ServerDetail | undefined,
  channelId: string | null,
): Talk {
  if (isAfkChannel(server, channelId)) return AFK;
  if (!server || !("channels" in server)) return TALKS;
  const channel = server.channels.find((c) => c.id === channelId);
  return channel ? talksIn(server, queryScopeUser(), channel) : TALKS;
}

/** Whether the call is in its server's AFK channel (GEL-198). */
export function callInAfkChannel(): boolean {
  const { status, serverId, channelId } = useVoice.getState();
  return (
    status === "joined" && isAfkChannel(knownMembership(serverId), channelId)
  );
}

/** The policy of the server and the channel the call is in. */
export function callVoicePolicy(): VoicePolicy {
  const { serverId, channelId } = useVoice.getState();
  const server = knownMembership(serverId);
  return voicePolicy(
    server,
    useMediaSettings.getState().voiceInput,
    channelTalk(server, channelId),
  );
}

/** Whether a server, the call's by default, lets the user go live
 * (`go_live`). One not known (yet) does, as in `voicePolicy`. */
export function mayGoLive(
  serverId: string | null = useVoice.getState().serverId,
): boolean {
  const server = knownMembership(serverId);
  return !server || can(server, "go_live");
}

/** The audio quality of the channel the call is in (GEL-158), as far as the
 * cache knows; a v0.24 server names none (remove in v0.26). */
export function callAudioQuality(): ChannelAudioQuality {
  const { serverId, channelId } = useVoice.getState();
  const server = knownMembership(serverId);
  if (!server || !("channels" in server)) return "standard";
  const channel = server.channels.find((c) => c.id === channelId);
  return channel?.audio_quality ?? "standard";
}

/** What the call's microphone may send at most; `null` without a cap. */
export function callAudioBitrate(): number | null {
  return audioBitrate(useMediaSettings.getState(), callAudioQuality());
}

/** Whether the call may capture and send the microphone: its server and
 * channel let the user speak and no moderator muted them (GEL-145). */
export function callMayCapture(): boolean {
  return callVoicePolicy().speak && !useVoice.getState().modMuted;
}

/** Why the microphone is locked: the AFK channel, the channel's roles, or
 * the server. */
export function speakLockHint(policy: VoicePolicy): string {
  if (policy.afk) return translate(voice, "controls.afkChannel");
  return policy.speakers
    ? onlyRolesNote("speak", policy.speakers)
    : translate(voice, "controls.speakNotAllowed");
}

/** Why a locked microphone button opens nothing: a moderator's mute
 * (GEL-145) or a missing right outlast the microphone test (GEL-170), which
 * is the reason only where neither holds. */
export function micLockHint(policy: VoicePolicy, modMuted: boolean): string {
  if (modMuted) return translate(voice, "moderation.muted");
  return policy.speak
    ? translate(voice, "controls.testMuted")
    : speakLockHint(policy);
}

/** Calls `listener` whenever a server's cached detail or the list changes;
 * returns the unsubscribe. */
export function onServerCacheChange(listener: () => void): () => void {
  return queryClient.getQueryCache().subscribe((event) => {
    if (event.query.queryKey[3] === "servers") listener();
  });
}

/** The policy of the call's server and channel, followed as the cache and
 * the user's choice change. Reads the cache only: it never loads a
 * server. */
export function useVoicePolicy(): VoicePolicy {
  const serverId = useVoice((s) => s.serverId);
  const channelId = useVoice((s) => s.channelId);
  const read = () => knownMembership(serverId);
  const server = useSyncExternalStore(onServerCacheChange, read, read);
  const chosen = useMediaSettings((s) => s.voiceInput);
  return voicePolicy(server, chosen, channelTalk(server, channelId));
}
