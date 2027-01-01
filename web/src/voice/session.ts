// Local voice state, capture and playback; mediasoup owns browser transport.
// Join updates the store immediately; ticket / ICE / getUserMedia run after.
// Camera and Live (a screen): local preview first, publish on the media path.
// Chat WS: presence (j/l/p/u).
// Own versioned Media WS: public mediasoup-client transport and source signaling.
// The parts of a call live beside it: sessionState.ts (the state every part
// shares), callMicrophone.ts, localVideo.ts, localSourceAudio.ts,
// receivedAudio.ts and videoLimits.ts.

import { noteAudioProcessing, onNoiseFilterRetry } from "./audioProcessing.ts";
import { forgetStrongFallback } from "./deepFilterNet.ts";
import { readSenderPriority } from "./mediaPriority.ts";
import {
  playCallSound,
  unlockCallSounds,
  stopCallSounds,
  setCallSoundsDeafened,
} from "./callSounds.ts";
import { ApiError, type ApiErrorCode } from "../api/client.ts";
import { errorMessage } from "../auth/rules.ts";
import { notify, notifyError } from "../components/toasts.ts";
import { translate } from "../i18n/catalog.ts";
import { voice as texts } from "../i18n/catalogs/voice.ts";
import { isDmTopic } from "../messages/notify.ts";
import { getGateway } from "../ws/client.ts";
import type {
  AccountFrame,
  ErrFrame,
  LiveLimit,
  SigEvent,
  TrackKind,
} from "../ws/protocol.ts";
import {
  applyVoiceJoin,
  applyVoiceLeave,
  useVoiceRoster,
  voiceOf,
} from "./roster.ts";
import {
  type MediaServerFrame,
  mediaWsUrl,
  openMediaSocket,
  requestMediaTicket,
  MEDIA_VERSION,
  MediaError,
  mediaErrorMessage,
  lostCallMessage,
  lostCause,
  newMediaPath,
  signallingSilent,
} from "./media.ts";
import { MediaPeer } from "./mediaPeer.ts";
import { resetPlaybackBoostForTests } from "./playbackBoost.ts";
import { hiddenCameras, useUserVolumes } from "./userVolume.ts";
import { keepVoicePlaces, useVoicePlaces } from "./voicePlaces.ts";
import {
  createMediaConnection,
  preloadMediaSdk,
  type MediaConnection,
  type MediaSender,
  type ReceivedSource,
} from "./mediasoupConnection.ts";
import type { ProducerCodecOptions } from "mediasoup-client/types";
import {
  attachDiagnostics,
  defaultCaps,
  detachDiagnostics,
  installDiagnosticsLogoutReset,
  noteDiagnosticEvent,
  resetDiagnostics,
  statsEntriesFromReport,
  useVoiceDiagnostics,
  type Caps,
  type VideoSource,
  type AudioSource,
} from "./diagnostics.ts";
import { followLiveCauses, forgetLiveCauses } from "./liveCauses.ts";
import {
  type MediaSettings,
  audioBitrate,
  sourceAudioBitrate,
  onMediaSettingsChange,
  sharesSourceAudio,
  streamProfileFps,
  useMediaSettings,
} from "./settings.ts";
import {
  configurePushToTalk,
  onPushToTalkGate,
  onPushToTalkKey,
} from "./pushToTalk.ts";
import { pushToTalkBinding } from "./shortcuts.ts";
import {
  callAudioBitrate,
  callAudioQuality,
  callMayCapture,
  callVoicePolicy,
  channelTalk,
  callInAfkChannel,
  knownMembership,
  mayGoLive,
  onServerCacheChange,
  voicePolicy,
  type VoicePolicy,
} from "./voicePolicy.ts";
import {
  IDLE_VOICE,
  showsMuted,
  useVoice,
  type LiveViewMode,
  type LostCause,
  type VoiceConnection,
  type VoiceParticipant,
  type VoiceState,
} from "./voiceStore.ts";
import { leftCall, watchedBefore } from "./leftCall.ts";
import { useLiveVolumes } from "./liveVolume.ts";
import { applySourceAudioChoice } from "./localSourceAudio.ts";
import {
  applyScreenMode,
  applyStreamProfile,
  bumpVideoEpoch,
  captureOpen,
  publishLocal,
  refreshCamera,
  startLocalVideo,
  stopLocalVideo,
} from "./localVideo.ts";
import {
  acquireMic,
  announceMicrophone,
  commitMicSend,
  disableAudio,
  discardFailedMicCandidate,
  disposeMicGain,
  dropMic,
  enqueueAudioCommit,
  noteMicLive,
  onDeviceChange,
  queueInputGain,
  refreshMic,
  reportJoinMicFailure,
  resumeOvertakenMic,
} from "./callMicrophone.ts";
import {
  applyLocalAudio,
  applySendBitrate,
  createVoiceSession,
  currentUserId,
  renewVoiceSession,
  defaultGetDisplayMedia,
  defaultGetUserMedia,
  type Direction,
  hasLiveTrack,
  hintTrack,
  type LocalVideo,
  logVoice,
  profileForVideoTrack,
  publishingConnection,
  type RecoverySlot,
  reportStreamOnce,
  sendPub,
  sendSeatFrame,
  setPub,
  stopTracks,
  syncMicState,
  voice,
  VOICE_EPOCHS,
  type VoiceDeps,
  type VoiceSession,
} from "./sessionState.ts";

import { keepCallIntent, takeCallIntent } from "./callIntent.ts";
import { PageReturn } from "./pageReturn.ts";
import { seatElsewhere, type Seat } from "./seatElsewhere.ts";
import { STATUS_REFUSED } from "./callStatus.ts";
import { SEAT_REFUSED } from "./roomSeat.ts";
export { retryMicrophone } from "./callMicrophone.ts";
export type { VoiceDeps, VoiceGateway } from "./sessionState.ts";
export {
  useVoice,
  type LiveViewMode,
  type LostCall,
  type RemoteVideo,
  type SourceAudioStatus,
  type VoiceConnection,
  type VoiceMic,
  type VoiceParticipant,
  type VoiceState,
  type VoiceStatus,
} from "./voiceStore.ts";

const ICE_DISCONNECTED_RESTART_DELAY_MS = 2000;

const ICE_RECOVERY_DEADLINE_MS = 10_000;

function clearRecovery(slot: RecoverySlot): void {
  for (const timer of slot.values()) clearTimeout(timer);
  slot.clear();
}

function clearSeatReconnectTimer(): void {
  clearRecovery(voice.seatRecoverySlot);
}

/** Call synchronously from a click so the browser grants playback activation. */
export function retryPlayback(): void {
  voice.receivedAudio.retry();
}

/**
 * A phone call or the lock screen can pause call audio while the page is
 * hidden. Replay it once the page is back; where that needs a gesture, the
 * refused replay raises the "Ton starten" recovery instead of staying silent.
 * The system may have ended the call's connections too (pageReturn.ts).
 */
function followVisibility(): void {
  if (document.visibilityState !== "visible") {
    voice.pageReturn?.hidden();
    return;
  }
  retryPlayback();
  voice.pageReturn?.shown();
}

function createPageReturn(): PageReturn {
  return new PageReturn({
    self: currentUserId,
    gateway: () => voice.deps?.gateway ?? getGateway(),
    resume: joinAgain,
    rebuild: () => {
      if (!seatNeedsRebuild()) return;
      voice.seatRetry.cancel();
      scheduleSeatRebuild(true);
    },
    rejoin: ({ serverId, channelId, channelName }) =>
      joinVoice({
        serverId,
        channelId,
        channelName,
        // The lost call's own choice: another tab may have changed the
        // device's since.
        muted: voice.preDeafenMuted,
      }),
    movedAway: (seated) => {
      if (useVoice.getState().status === "joined") endCall(seated);
      else dismissLostCall();
      notify(translate(texts, "call.movedAway"));
    },
    restored: () => noticeResumed(translate(texts, "call.interrupted")),
  });
}

const defaultDeps = (): VoiceDeps => ({
  gateway: getGateway(),
  userId: currentUserId,
  createMediaConnection,
  getUserMedia: defaultGetUserMedia,
  getDisplayMedia: defaultGetDisplayMedia,
  fetchTicket: requestMediaTicket,
  openMedia: openMediaSocket,
  onError: notifyError,
  random: Math.random,
});

export function configureVoice(next: Partial<VoiceDeps>): void {
  voice.deps = { ...(voice.deps ?? defaultDeps()), ...next };
  ensureBound();
}

function ensureBound(): void {
  if (voice.bound) return;
  voice.pageReturn = createPageReturn();
  voice.deps ??= defaultDeps();
  const { gateway } = voice.deps;
  gateway.onSig(onSig);
  gateway.onErr(onErr);
  gateway.onReady(onReady);
  gateway.onResync(onResync);
  gateway.onPathDoubt(probeMedia);
  gateway.onAccount(onAccount);
  onMediaSettingsChange(handleSettingsChange);
  voice.unsubscribeFilterRetry?.();
  // "Erneut versuchen": the chosen filter again, also after it failed in
  // the call and the browser's filters stood in.
  voice.unsubscribeFilterRetry = onNoiseFilterRetry(() => {
    voice.micForceBrowser = false;
    if (useVoice.getState().status === "joined") void refreshMic();
  });
  voice.unsubscribeUserVolumes?.();
  voice.unsubscribeUserVolumes = useUserVolumes.subscribe((next, prev) => {
    voice.receivedAudio.applyUserVolumes();
    followHiddenCameras(hiddenCameras(next.users), hiddenCameras(prev.users));
  });
  voice.unsubscribeVoicePlaces?.();
  voice.unsubscribeVoicePlaces = useVoicePlaces.subscribe(() =>
    voice.receivedAudio.applyUserVolumes(),
  );
  voice.unsubscribeLiveVolumes?.();
  voice.unsubscribeLiveVolumes = useLiveVolumes.subscribe(() =>
    voice.receivedAudio.applyLiveVolumes(),
  );
  voice.unsubscribeLiveCauses?.();
  voice.unsubscribeLiveCauses = useVoiceDiagnostics.subscribe((next, prev) => {
    if (next.pictures !== prev.pictures) followLiveCauses();
  });
  onPushToTalkGate(applyLocalAudio);
  onPushToTalkKey(soundPushToTalk);
  voice.unsubscribePushToTalk?.();
  voice.unsubscribePushToTalk = useVoice.subscribe((next, prev) => {
    if (next.status !== prev.status || next.channelId !== prev.channelId)
      forgetLiveCauses();
    if (next.status !== prev.status) {
      syncPushToTalk();
      bindMediaSession(next.status === "joined");
    }
    if (
      next.status !== prev.status ||
      next.muted !== prev.muted ||
      next.deafened !== prev.deafened ||
      next.modMuted !== prev.modMuted ||
      next.testMuted !== prev.testMuted
    )
      syncMicrophoneActive(next);
    if (
      next.status !== prev.status ||
      next.channelId !== prev.channelId ||
      next.muted !== prev.muted ||
      next.deafened !== prev.deafened
    )
      syncCallIntent(next);
    if (
      next.status !== prev.status ||
      next.channelId !== prev.channelId ||
      next.connection !== prev.connection ||
      next.lostCall !== prev.lostCall
    ) {
      // A call just lost is followed once it is left (rollbackSeat): joined
      // again from here, its leave would take the new seat.
      if (!next.lostCall) voice.pageReturn?.follow();
    }
  });
  voice.unsubscribeVoicePolicy?.();
  voice.unsubscribeVoicePolicy = onServerCacheChange(() => {
    followVoicePolicy();
    followLiveRight();
    followAudioQuality();
  });
  syncPushToTalk();
  // Re-adding the same listener after a rebind is a no-op.
  if (typeof document !== "undefined") {
    document.addEventListener("visibilitychange", followVisibility);
    // A reload in the background: the call it resumes is followed too.
    if (document.visibilityState === "hidden") voice.pageReturn.hidden();
  }
  if (typeof navigator !== "undefined")
    navigator.mediaDevices?.addEventListener?.("devicechange", onDeviceChange);
  voice.bound = true;
}

/** The tab keeps the call it is in for a reload (GEL-290). Every way a
 * call ends goes through the idle state, so each one forgets it: leaving,
 * a kick or ban, lost access, a connection lost for good. */
function syncCallIntent(state: VoiceState): void {
  const userId = currentUserId();
  keepCallIntent(
    state.status === "joined" && userId && state.serverId && state.channelId
      ? {
          userId,
          serverId: state.serverId,
          channelId: state.channelId,
          channelName: state.channelName ?? "",
          muted: voice.preDeafenMuted,
          deafened: state.deafened,
        }
      : null,
  );
}

/**
 * GEL-304: the account took the call over on another device. The gateway
 * dropped this device's seat already, so the call ends here without a
 * leave, and neither a reload nor a rejoin still waiting brings it back.
 */
function onAccount(frame: AccountFrame): void {
  if (frame.op === "vr") {
    followRemoval(frame);
    return;
  }
  if (frame.op !== "vm") return;
  voice.pageReturn?.forget();
  if (useVoice.getState().status === "joined") {
    endCall(false);
    notify(translate(texts, "call.movedAway"));
  }
  keepCallIntent(null);
}

/**
 * A moderator took this device's seat (GEL-145), or the server moved an
 * idle member to its AFK channel (GEL-198). The gateway dropped the seat
 * already, so the call ends here without a leave, and says so. Moved (`to`),
 * the call goes on in that channel at once, with the user's own microphone
 * and headset; disconnected, the user may join again. In a conversation
 * (GEL-322) a block or leaving the group takes the seat.
 */
function followRemoval(frame: {
  s: string;
  c: string;
  to?: string;
  r?: string;
}): void {
  const state = useVoice.getState();
  if (
    state.status !== "joined" ||
    state.serverId !== frame.s ||
    state.channelId !== frame.c
  )
    return;
  const from = state.channelName ?? translate(texts, "call.voiceChannel");
  endCall(false);
  if (!frame.to) {
    notify(
      isDmTopic(frame.s, frame.c)
        ? translate(texts, "call.closed")
        : translate(texts, "moderation.disconnected", { channel: from }),
    );
    return;
  }
  const channelName = voiceChannelName(frame.s, frame.to);
  joinVoice({ serverId: frame.s, channelId: frame.to, channelName });
  notify(
    translate(
      texts,
      frame.r === "afk" ? "call.movedIdle" : "moderation.moved",
      {
        channel: channelName,
      },
    ),
  );
}

/** A channel's name as the cached server holds it. */
function voiceChannelName(serverId: string, channelId: string): string {
  const server = knownMembership(serverId);
  const channel =
    server && "channels" in server
      ? server.channels.find((item) => item.id === channelId)
      : undefined;
  return channel?.name ?? translate(texts, "call.voiceChannel");
}

/**
 * GEL-145: a moderator muted or deafened the user for everyone, or lifted
 * it. Muted, the microphone goes and stays unpublished; the gateway and the
 * media server refuse it anyway. Lifted, the user's own choice applies
 * again: a new seat, whose ticket allows the microphone, captures it.
 * Deafened, the call is silent.
 */
function followModeration(next: {
  modMuted: boolean;
  modDeafened: boolean;
}): void {
  const state = useVoice.getState();
  if (
    state.modMuted === next.modMuted &&
    state.modDeafened === next.modDeafened
  )
    return;
  useVoice.setState(next);
  // Each change ends the media seat on purpose: the revocation it brings is
  // no disagreement between the servers, so it must not end the call.
  voice.seatRevocations = [];
  if (next.modMuted && !state.modMuted) dropMic();
  applyLocalAudio();
  if (!next.modMuted && state.modMuted && callVoicePolicy().speak) {
    voice.micCaptureJoin = -1;
    rebuildSeat();
  }
}

/** How long the notice of a resumed call stays: long enough to leave. */
const RESUMED_NOTICE_MS = 10_000;

/**
 * GEL-290: after a reload, join the call this tab was in, with the
 * microphone and headset as they were, and say so with a way to leave.
 * Looks once per page: a later sign-in in this tab finds nothing.
 */
export function resumeCall(userId: string): void {
  if (voice.resumeChecked) return;
  voice.resumeChecked = true;
  const intent = takeCallIntent(userId);
  if (!intent || useVoice.getState().status === "joined") return;
  rememberJoinFlags(intent.muted, intent.deafened);
  const channelName =
    intent.channelName || translate(texts, "call.voiceChannel");
  joinVoice({
    serverId: intent.serverId,
    channelId: intent.channelId,
    channelName,
  });
  noticeResumed(
    isDmTopic(intent.serverId, intent.channelId)
      ? translate(texts, "call.resumedWith", { name: channelName })
      : translate(texts, "call.resumed", { channel: channelName }),
  );
}

/** Says that the call goes on without the user's doing, with a way out. */
function noticeResumed(message: string): void {
  notify(message, {
    action: { label: translate(texts, "call.leave"), onClick: leaveVoice },
    duration: RESUMED_NOTICE_MS,
  });
}

type CallMediaSession = MediaSession & {
  setMicrophoneActive?: (active: boolean) => Promise<void> | void;
};

function callMediaSession(): CallMediaSession | null {
  return typeof navigator !== "undefined" && navigator.mediaSession
    ? navigator.mediaSession
    : null;
}

/** Headset buttons and the system's call controls: mute and hang up while
 * in a call. */
function bindMediaSession(joined: boolean): void {
  const session = callMediaSession();
  if (!session) return;
  const handlers = [
    ["togglemicrophone", () => toggleMute()],
    ["hangup", () => leaveVoice()],
  ] as const;
  for (const [action, handler] of handlers) {
    try {
      // Not in the DOM typings yet; Chromium has them for calls.
      session.setActionHandler(
        action as MediaSessionAction,
        joined ? handler : null,
      );
    } catch {
      // Browsers without call actions throw for them.
    }
  }
}

function syncMicrophoneActive(state: VoiceState): void {
  const session = callMediaSession();
  if (!session?.setMicrophoneActive || state.status !== "joined") return;
  try {
    void Promise.resolve(
      session.setMicrophoneActive(
        !(showsMuted(state) || state.deafened || state.modMuted),
      ),
    ).catch(() => undefined);
  } catch {
    // Best effort, like the actions.
  }
}

function upsert(
  participants: Record<string, VoiceParticipant>,
  userId: string,
): Record<string, VoiceParticipant> {
  if (participants[userId]) return participants;
  return { ...participants, [userId]: { pubs: [] } };
}

function noteReceived(
  userId: string,
  kind: "v" | "s",
  stream: MediaStream,
  track: MediaStreamTrack,
): void {
  // Retire an old tile alias before binding the SDK Consumer's current source.
  for (const [publisher, sources] of voice.receivedVideo) {
    for (const previousKind of ["v", "s"] as const) {
      if (
        (publisher !== userId || previousKind !== kind) &&
        sources[previousKind]?.getVideoTracks().includes(track)
      ) {
        forgetReceived(publisher, previousKind);
      }
    }
  }
  const prev = voice.receivedVideo.get(userId) ?? {};
  voice.receivedVideo.set(userId, { ...prev, [kind]: stream });
  track.addEventListener("ended", () => {
    const held = voice.receivedVideo.get(userId);
    if (!held || held[kind] !== stream) return;
    const next = { ...held };
    delete next[kind];
    if (!next.v && !next.s) voice.receivedVideo.delete(userId);
    else voice.receivedVideo.set(userId, next);
    dropRemote(userId, kind);
    if (kind === "s") liveMediaEnded(userId);
  });
}

/** An explicit unpublish ends that tile. A later `t:"p"` must not restore it. */
function forgetReceived(userId: string, kind: "v" | "s"): void {
  const held = voice.receivedVideo.get(userId);
  if (held?.[kind]) {
    const next = { ...held };
    delete next[kind];
    if (!next.v && !next.s) voice.receivedVideo.delete(userId);
    else voice.receivedVideo.set(userId, next);
  }
  dropRemote(userId, kind);
}

function reattachReceived(userId: string, kind: "v" | "s"): void {
  const stream = voice.receivedVideo.get(userId)?.[kind];
  if (!stream) return;
  const dead = stream
    .getVideoTracks()
    .some((track) => track.readyState === "ended");
  if (dead) return;
  const state = useVoice.getState();
  if (
    kind !== "v" &&
    state.sourceWatchSupported &&
    !state.sourceSubscriptions[userId]?.[kind]
  )
    return;
  const current = state.remote[userId] ?? {};
  if (current[kind] === stream) return;
  useVoice.setState({
    remote: {
      ...state.remote,
      [userId]: { ...current, [kind]: stream },
    },
  });
}

function dropRemote(userId: string, kind: "v" | "s"): void {
  const state = useVoice.getState();
  if (!state.remote[userId]) return;
  const current = { ...state.remote[userId] };
  delete current[kind];
  const next = { ...state.remote };
  if (!current.v && !current.s) {
    delete next[userId];
  } else {
    next[userId] = current;
  }
  useVoice.setState({ remote: next });
}

/** A peer's flags, and a Live their reconnect announces again, follow their
 * join within moments: until then they say how they arrive, not a change. */
const PEER_SETTLE_MS = 2000;

function settled(userId: string): boolean {
  const peer = voice.peers.get(userId);
  return peer !== undefined && Date.now() - peer.since >= PEER_SETTLE_MS;
}

/** The key's own cue, only where it opens or closes a microphone. */
function soundPushToTalk(down: boolean): void {
  const { muted, deafened, modMuted, testMuted } = useVoice.getState();
  if (muted || deafened || modMuted || testMuted) return;
  if (hasLiveTrack(voice.localStream, "audio"))
    playCallSound(down ? "pttOn" : "pttOff");
}

/** `userId` starts or stops watching; only the own Live on air sounds, not
 * what a reconnect repeats. */
function noteViewer(userId: string, watches: boolean, replay = false): void {
  const { localScreen, deafened, modDeafened } = useVoice.getState();
  const quiet =
    replay ||
    voice.awaitingJoin !== null ||
    !localScreen ||
    deafened ||
    modDeafened;
  const cue = voice.viewers.note(userId, watches, quiet);
  if (cue) playCallSound(cue);
}

function othersIn(participants: Record<string, VoiceParticipant>): string[] {
  const self = currentUserId();
  return Object.keys(participants).filter((id) => id !== self);
}

function onSig(event: SigEvent): void {
  voice.pageReturn?.onSig(event);
  const state = useVoice.getState();
  const inRoom =
    state.status === "joined" &&
    event.s === state.serverId &&
    event.c === state.channelId;
  if (!inRoom) {
    return;
  }
  const userId = event.u;
  if (!userId) return;
  switch (event.t) {
    case "j":
      if (userId === currentUserId())
        followModeration({
          modMuted: event.sm === true,
          modDeafened: event.sd === true,
        });
      if (userId !== currentUserId()) {
        if (!event.replay && !state.participants[userId])
          playCallSound("joinOther");
        voice.peers.set(userId, { since: Date.now(), muted: event.m === true });
        // Back before the Live's picture ended: the Live ran on.
        voice.watchedAway.delete(userId);
      }
      if (
        userId === currentUserId() &&
        voice.awaitingJoin &&
        event.c === voice.awaitingJoin.channelId
      ) {
        // The room's replay comes before this own `j`. Settled while the
        // join is still awaited, so a watch that ended is not announced.
        settleWatches(state.participants);
        keepVoicePlaces(othersIn(state.participants));
        voice.awaitingJoin = null;
        if (voice.soundOnJoin) {
          voice.soundOnJoin = false;
          playCallSound("joinSelf");
        }
        if (voice.republishOnJoin) {
          voice.republishOnJoin = false;
          reannounceActive();
        } else {
          // A new seat holds no watches: the room learns ours again.
          announceWatches();
        }
      }
      useVoice.setState({
        participants: upsert(state.participants, userId),
      });
      return;
    case "l":
      if (userId === currentUserId()) {
        return;
      }
      {
        // First: the leave's own cue replaces it, where that one plays.
        noteViewer(userId, false);
        if (state.participants[userId]) playCallSound("leaveOther");
        if (state.participants[userId]?.pubs.includes("s"))
          voice.autoWatch.ownerLeft(userId);
        voice.peers.delete(userId);
        const next = { ...state.participants };
        delete next[userId];
        useVoice.setState({ participants: next });
        // While the room is replayed after a reconnect, the own `j` settles
        // it once for everyone.
        if (!voice.awaitingJoin) keepVoicePlaces(othersIn(next));
        // Gateway absence is not the end of the media track. The tile
        // stays until the receiver track or this peer connection ends.
        // A watched Live without its picture ended with the leave; one
        // whose picture still arrives ends with it (liveMediaEnded).
        setLiveLimit(userId, null);
        if (state.sourceSubscriptions[userId]?.s) ownerAway(userId);
        else forgetLiveCauses(userId);
      }
      return;
    case "m": {
      // A change sounds, a repeat does not: the gateway sends the aggregate
      // of all of a peer's seats, also after a deafen or a seat leaving.
      if (userId === currentUserId()) return;
      const muted = event.on === true;
      const peer = voice.peers.get(userId);
      if (peer?.muted !== muted && settled(userId))
        playCallSound(muted ? "muteOther" : "unmuteOther");
      voice.peers.set(userId, { since: peer?.since ?? Date.now(), muted });
      return;
    }
    case "w": {
      const me = currentUserId();
      if (me && userId !== me)
        noteViewer(userId, event.w?.includes(me) === true, event.replay);
      return;
    }
    case "q":
      setLiveLimit(userId, event.r ?? null);
      return;
    case "sm":
    case "sd": {
      if (userId !== currentUserId()) return;
      const on = event.on === true;
      const { modMuted, modDeafened } = useVoice.getState();
      followModeration(
        event.t === "sm"
          ? { modMuted: on, modDeafened }
          : { modMuted, modDeafened: on },
      );
      return;
    }
    case "p":
    case "u": {
      if (!event.k) return;
      if (event.t === "p" && event.k === "s" && userId === currentUserId())
        voice.awaitingScreen = null;
      const current = state.participants[userId] ?? { pubs: [] };
      // My own Live sounds where it starts and stops (localVideo.ts).
      if (event.k === "s" && userId !== currentUserId()) {
        const live = current.pubs.includes("s");
        if (event.t === "p" && !live && settled(userId))
          playCallSound("liveStart", { remote: true });
        if (event.t === "u" && live) playCallSound("liveEnd", { remote: true });
      }
      const pubs =
        event.t === "p"
          ? current.pubs.includes(event.k)
            ? current.pubs
            : [...current.pubs, event.k]
          : current.pubs.filter((kind) => kind !== event.k);
      useVoice.setState({
        participants: {
          ...state.participants,
          [userId]: { pubs },
        },
      });
      if (event.k === "s") setLiveLimit(userId, null);
      if (event.t === "u" && event.k === "sa")
        voice.receivedAudio.dropSource(userId);
      if (event.k === "v" || event.k === "s") {
        if (event.t === "u") {
          // Gateway `t:"l"` keeps a track that is still arriving. `t:"u"`
          // means that the camera or a Live actually ended.
          forgetReceived(userId, event.k);
          if (event.k !== "v") voice.receivedAudio.dropSource(userId);
          if (event.k === "s" && userId !== currentUserId()) {
            endWatch(userId);
            voice.autoWatch.liveEnded(userId);
          }
        } else if (userId !== currentUserId()) {
          reattachReceived(userId, event.k);
          if (
            event.k === "s" &&
            !event.replay &&
            !voice.awaitingJoin &&
            !current.pubs.includes("s")
          )
            watchNewLive(userId);
        }
      }
      return;
    }
    default:
      return;
  }
}

/** What limits `owner`'s Live on their side, as the gateway says. */
function setLiveLimit(owner: string, limit: LiveLimit | null): void {
  const { [owner]: before, ...others } = useVoice.getState().liveLimits;
  if (before === (limit ?? undefined)) return;
  useVoice.setState({
    liveLimits: limit ? { ...others, [owner]: limit } : others,
  });
}

/** Why the gateway refused a join, as the error the user is shown. The end
 * of a timeout or a waiting period is not in the frame: its sentence goes
 * without it. */
const JOIN_REFUSALS: readonly ApiErrorCode[] = [
  "forbidden",
  "not_found",
  "bad_request",
  "timed_out",
  "waiting_period",
];

/** Why the server refuses a conversation's call (GEL-322): `r` of the
 * gateway's refusal, the code of the media ticket's. */
const CALL_REFUSALS: readonly ApiErrorCode[] = [
  "call_over",
  "call_unavailable",
  "blocked",
  "peer_deleted",
];

/** A refused join as the user is shown it: a block keeps from calling here,
 * not from writing. */
function joinError(code: ApiErrorCode, reason?: string): Error {
  if (code === "blocked") return new Error(translate(texts, "call.blocked"));
  return new ApiError(code, 0, errorMessage(code), {}, null, { reason });
}

function onErr(err: ErrFrame): void {
  // About the channel's status (callStatus.ts) or a seat of the room view
  // (roomSeat.ts), not the call.
  if (err.r === STATUS_REFUSED || err.r === SEAT_REFUSED) return;
  const pending = voice.awaitingJoin;
  // A frame the server failed on comes back without its channel.
  if (pending && err.e === "internal" && !err.s) {
    joinLost(pending);
    return;
  }
  const refusal =
    CALL_REFUSALS.find((code) => code === err.r) ??
    JOIN_REFUSALS.find((code) => code === err.e);
  if (
    pending &&
    err.s === pending.serverId &&
    err.c === pending.channelId &&
    refusal
  ) {
    const state = useVoice.getState();
    if (state.channelId === pending.channelId) {
      voice.awaitingJoin = null;
      voice.awaitingScreen = null;
      stopPeer();
      vacateSelf(pending.serverId, pending.channelId);
      useVoice.setState({
        ...IDLE_VOICE,
        playbackBlocked: state.playbackBlocked,
      });
      voice.deps?.onError?.(joinError(refusal, err.r));
    }
    return;
  }
  if (
    voice.awaitingScreen &&
    !voice.awaitingJoin &&
    err.s === voice.awaitingScreen.serverId &&
    err.c === voice.awaitingScreen.channelId &&
    err.e === "forbidden"
  ) {
    // Refused to go live: the seat stays, the screen capture ends.
    voice.awaitingScreen = null;
    if (useVoice.getState().sharing) stopLocalVideo("s");
    voice.deps?.onError?.(new Error(translate(texts, "live.notAllowed")));
  }
}

function onReady(): void {
  voice.soundOnJoin = false;
  stopCallSounds();
  if (!voice.pageReturn?.gatewayReady()) joinAgain();
}

/** The join `pending` may have got lost in the server: see `repeatJoin`. It
 * goes again only for the call it was sent for, so never after leaving,
 * moving or joining anew. */
function joinLost(pending: NonNullable<VoiceSession["awaitingJoin"]>): void {
  voice.repeatJoin = () => {
    // The page's return joins by itself once it knows the account's place.
    if (voice.pageReturn?.holds) return;
    voice.repeatJoin = null;
    if (voice.awaitingJoin === pending) joinAgain();
  };
}

/** The joins that got lost with the server's Redis go again over this time,
 * not all at the same moment. */
const REJOIN_SPREAD_MS = 1_000;

/** The server lost its Redis, with every seat in it, and has it back. */
function onResync(): void {
  const pending = voice.awaitingJoin;
  if (!pending) return;
  joinLost(pending);
  const before = seatedElsewhere(pending);
  const random = voice.deps?.random ?? Math.random;
  setTimeout(() => {
    if (voice.awaitingJoin !== pending || voice.pageReturn?.holds) return;
    if (!before && seatedElsewhere(pending)) {
      // Joined on another device meanwhile, which only the roster tells.
      endCall(false);
      notify(translate(texts, "call.movedAway"));
      return;
    }
    voice.repeatJoin?.();
  }, random() * REJOIN_SPREAD_MS);
}

function seatedElsewhere(here: Seat): boolean {
  const self = currentUserId();
  const { byServer } = useVoiceRoster.getState();
  return self !== null && seatElsewhere(byServer, self, here) !== null;
}

/** The gateway is back: the call's seat again, and its media connection
 * where that went too. */
function joinAgain(): void {
  const state = useVoice.getState();
  if (state.status !== "joined" || !state.serverId || !state.channelId) {
    return;
  }
  const self = currentUserId();
  const rebuilds = seatNeedsRebuild();
  const keepMedia = voice.seat.isOpen() && !rebuilds;
  voice.peers.clear();
  useVoice.setState({
    participants: self
      ? { [self]: state.participants[self] ?? { pubs: [] } }
      : {},
    liveLimits: {},
    // A live Consumer does not emit another source callback. Keep the
    // streams VoiceRoom is already showing.
    remote: keepMedia ? state.remote : {},
  });
  occupySelf(state);
  voice.awaitingJoin = { serverId: state.serverId, channelId: state.channelId };
  voice.republishOnJoin = keepMedia;
  voice.deps?.gateway.send({
    op: "sig",
    t: "j",
    s: state.serverId,
    c: state.channelId,
  });
  if (showsMuted(state)) sendFlag("m", state.serverId, state.channelId, true);
  if (state.deafened) sendFlag("d", state.serverId, state.channelId, true);
  if (rebuilds) scheduleSeatRebuild(true);
}

/** Whether the media connection has actually closed or failed. An open
 * socket whose rebuild was held back is one of those; a start still under
 * way, which has no socket yet, is not. */
function seatNeedsRebuild(): boolean {
  const { generation } = voice.seat;
  if (voice.heldRebuild === generation) return true;
  const starting =
    voice.seatStarting !== 0 && voice.seatStarting === generation;
  return !voice.seat.isOpen() && !starting;
}

function diagnosticVideoSources(): Record<string, VideoSource> {
  const sources: Record<string, VideoSource> = {};
  const camera = voice.cameraStream?.getVideoTracks()[0];
  const screen = voice.screenStream?.getVideoTracks()[0];
  if (camera) sources[camera.id] = "camera";
  if (screen) sources[screen.id] = "screen";
  for (const source of voice.seat.connection?.consumers() ?? []) {
    if (source.k === "v") sources[source.track.id] = "camera";
    if (source.k === "s") sources[source.track.id] = "screen";
  }
  return sources;
}

function diagnosticAudioSources(): Record<string, AudioSource> {
  const sources: Record<string, AudioSource> = {};
  for (const track of voice.screenStream?.getAudioTracks() ?? [])
    sources[track.id] = "screen-audio";
  voice.receivedAudio.diagnosticSources(sources);
  return sources;
}

/** The seat's microphones for the speaking indicator: the own sender and
 * every received microphone, never screen or Live sound. `capture` is the
 * own microphone before Gelabber's noise filter and input gate (the
 * browser's own processing is in it). */
export function voiceMicrophones(): {
  self: string | null;
  sender: MediaSender | undefined;
  received: ReceivedSource[];
  capture: MediaStreamTrack | null;
} {
  const connection = voice.seat.connection;
  return {
    self: currentUserId(),
    sender: connection?.sender("a"),
    capture: voice.rawMicStream?.getAudioTracks()[0] ?? null,
    received: (connection?.consumers() ?? []).filter(
      (source) => source.kind === "audio" && source.k === "a",
    ),
  };
}

function voiceStreaming(): boolean {
  const state = useVoice.getState();
  return state.camera || state.sharing;
}

function voiceCaps(): Caps {
  const base = defaultCaps();
  const senders = (voice.seat.connection?.senders() ?? []).filter(
    (sender) =>
      sender.track?.kind === "video" && sender.track.readyState !== "ended",
  );
  const profiles = senders.map((sender) => profileForVideoTrack(sender.track!));
  const videoLimits: NonNullable<Caps["videoLimits"]> = {};
  for (const [index, sender] of senders.entries()) {
    const source = diagnosticVideoSources()[sender.track!.id];
    if (!source) continue;
    const encodings = sender.getParameters?.().encodings;
    const hasBitrates =
      encodings?.length &&
      encodings.every(
        (encoding) =>
          typeof encoding.maxBitrate === "number" &&
          Number.isFinite(encoding.maxBitrate) &&
          encoding.maxBitrate > 0,
      );
    const maxBitrate = hasBitrates
      ? encodings.reduce((sum, encoding) => sum + encoding.maxBitrate!, 0)
      : null;
    const maxFps =
      Math.max(
        0,
        ...(encodings ?? []).map((encoding) => encoding.maxFramerate ?? 0),
      ) || streamProfileFps(profiles[index] ?? "balanced");
    videoLimits[source] = { maxBitrate, maxFps };
  }
  const audioLimits: NonNullable<Caps["audioLimits"]> = {};
  for (const sender of voice.seat.connection?.senders() ?? []) {
    if (sender.track?.kind !== "audio") continue;
    const encodings = sender.getParameters?.().encodings;
    if (!encodings?.length) continue;
    const kind = sender.sourceKind;
    const source: AudioSource = kind === "sa" ? "screen-audio" : "voice";
    audioLimits[source] = encodings.every(
      (encoding) => typeof encoding.maxBitrate === "number",
    )
      ? encodings.reduce((sum, encoding) => sum + encoding.maxBitrate!, 0)
      : null;
  }
  const active = Object.values(videoLimits);
  const senderPriorities: NonNullable<Caps["senderPriorities"]> = {};
  for (const sender of voice.seat.connection?.senders() ?? []) {
    if (!sender.track) continue;
    const kind = sender.sourceKind;
    const source =
      sender.track.kind === "audio"
        ? kind === "sa"
          ? "screen-audio"
          : "voice"
        : diagnosticVideoSources()[sender.track.id];
    if (source) senderPriorities[source] = readSenderPriority(sender);
  }
  return {
    ...base,
    audioLimits,
    senderPriorities,
    sourceAudioMaxBitrate: sourceAudioBitrate(),
    videoSendBudget: active.length
      ? active.every((cap) => cap.maxBitrate !== null)
        ? active.reduce((sum, cap) => sum + (cap.maxBitrate ?? 0), 0)
        : null
      : base.videoSendBudget,
    videoMaxFps: active.length
      ? Math.max(...active.map((cap) => cap.maxFps))
      : base.videoMaxFps,
    videoLimits,
    video: {
      roomCodecs: null,
      encoders: null,
      decodesAv1: null,
      ...voice.seat.connection?.videoChoice(),
    },
  };
}

function attachSeatDiagnostics(generation: number): void {
  attachDiagnostics({
    role: "voice",
    caps: voiceCaps,
    streaming: voiceStreaming,
    videoSources: diagnosticVideoSources,
    audioSources: diagnosticAudioSources,
    getReport: async () => {
      const pc = voice.seat.connection;
      if (voice.seat.generation !== generation || !pc?.getStats) return null;
      try {
        return statsEntriesFromReport(await pc.getStats());
      } catch {
        return null;
      }
    },
  });
}

function codecOptionsFor(kind: TrackKind): ProducerCodecOptions {
  if (kind === "v" || kind === "s") return {};
  const source = kind === "sa";
  const original = useMediaSettings.getState().processingMode === "original";
  const bitrate = source ? sourceAudioBitrate() : callAudioBitrate();
  return {
    opusFec: true,
    opusDtx: !source && !original,
    opusStereo: source || original,
    // A missing Opus hint selects libwebrtc's low default even without an RTP cap.
    opusMaxAverageBitrate: bitrate ?? (source || original ? 510_000 : 128_000),
  };
}

function receiveSource(source: ReceivedSource): void {
  voice.receivedIdentity.set(source.track, source);
  attachIncoming(source.track, source.stream);
}

function closeReceivedSource(source: ReceivedSource): void {
  if (voice.receivedIdentity.get(source.track) !== source) return;
  voice.receivedIdentity.delete(source.track);
  voice.receivedAudio.close(source.track, source.kind === "audio");
  if (source.kind === "audio") return;
  if (source.k !== "v" && source.k !== "s") return;
  const held = voice.receivedVideo.get(source.owner)?.[source.k];
  if (held === source.stream) {
    forgetReceived(source.owner, source.k);
  }
  if (source.k === "s") liveMediaEnded(source.owner);
}

function makeMediaConnection(
  peer: MediaPeer,
  generation: string,
  iceServers: RTCIceServer[],
  mine: number,
): MediaConnection {
  const current = () => peer.generation === mine;
  const connection = (
    voice.deps?.createMediaConnection ?? createMediaConnection
  )({
    generation,
    iceServers,
    request: (method, data, deadlineEpochMs) =>
      peer.request(method, data, deadlineEpochMs),
    codecOptions: codecOptionsFor,
    onConsumer: (source) => {
      if (current()) receiveSource(source);
    },
    onConsumerClosed: (source) => {
      if (current()) closeReceivedSource(source);
    },
    onTransportState: (direction, state) => {
      if (current()) onTransportState(direction, state, mine);
    },
    onError: (error, fatal) => {
      if (!current()) return;
      // A fatal error is followed by "failed", and the rebuild handles it.
      if (fatal)
        logVoice("warn", "media-error", {
          code: error instanceof MediaError ? error.code : String(error),
        });
      else voice.deps?.onError?.(error);
    },
    onFullLayer: () => {
      if (current() && peer.connection)
        void voice.videoBudget.enqueue(peer.connection).catch(() => {});
    },
    onRepublished: () => {
      // New senders: the upload budget and priorities go on them again.
      if (!current() || !peer.connection) return;
      void voice.videoBudget.enqueue(peer.connection).catch(() => {});
      void applySendBitrate().catch(() => {});
    },
  });
  peer.connection = connection;
  return connection;
}

/** Reports the connection; observed only, the retries do not read it. */
function setConnection(connection: VoiceConnection): void {
  if (useVoice.getState().connection !== connection)
    useVoice.setState({ connection });
}

function stopPeer(preserveCapture = false): void {
  if (!preserveCapture) voice.micForceBrowser = false;
  if (!preserveCapture) {
    voice.micFailure = null;
    voice.micFellBack = false;
  }
  if (!preserveCapture) {
    voice.micOvertaken = false;
    voice.micJoin += 1;
  }
  if (!preserveCapture) voice.awaitingScreen = null;
  if (!preserveCapture) {
    voice.seatRevocations = [];
    voice.mediaPath = newMediaPath();
  }
  voice.seatRetry.cancel(!preserveCapture);
  // A rebuild keeps what is captured, and with it a picker or camera prompt
  // that is still open: what the user answers there goes to the next
  // connection.
  const open = new Set<LocalVideo>();
  if (preserveCapture) {
    for (const [kind, stream] of [
      ["v", voice.cameraStream],
      ["s", voice.screenStream],
    ] as const) {
      if (stream && !hasLiveTrack(stream, "video")) stopLocalVideo(kind);
    }
    for (const kind of ["v", "s"] as const)
      if (captureOpen(kind)) open.add(kind);
  }
  voice.streamReported = false;
  clearSeatReconnectTimer();
  clearRecovery(voice.seatRecoverySlot);
  detachDiagnostics("voice");
  voice.seat.close();
  // GEL-454: a Live whose owner left the room ends with its picture, and
  // the pictures went with this connection.
  for (const owner of [...voice.watchedAway]) endWatch(owner);
  voice.micEpoch += 1;
  voice.cameraProfileEpoch += 1;
  voice.screenProfileEpoch += 1;
  // The epoch is what an open capture is held to when it answers.
  for (const kind of ["v", "s"] as const)
    if (!open.has(kind)) bumpVideoEpoch(kind);
  voice.audioCommitChain = Promise.resolve();
  voice.cameraCommitChain = Promise.resolve();
  voice.videoBudget.reset();
  // The next connection announces what it publishes itself.
  voice.announced.clear();
  for (const stream of voice.pendingMicRaw) stopTracks(stream);
  voice.pendingMicRaw.clear();
  for (const stream of voice.pendingCameraStreams) stopTracks(stream);
  voice.pendingCameraStreams.clear();
  // A rebuild keeps what is picked already: its profile, or the switch of the
  // Live's source, is still under way.
  if (!preserveCapture) {
    for (const stream of voice.pendingDisplayStreams) stopTracks(stream);
    voice.pendingDisplayStreams.clear();
  }
  if (
    !preserveCapture ||
    !hasLiveTrack(voice.localStream, "audio") ||
    (voice.rawMicStream && !hasLiveTrack(voice.rawMicStream, "audio"))
  ) {
    stopTracks(voice.localStream);
    stopTracks(voice.rawMicStream);
    disposeMicGain();
    voice.localStream = null;
    voice.rawMicStream = null;
  }
  if (!preserveCapture || !hasLiveTrack(voice.cameraStream, "video")) {
    stopTracks(voice.cameraStream);
    voice.cameraStream = null;
  }
  if (!preserveCapture || !hasLiveTrack(voice.screenStream, "video")) {
    stopTracks(voice.screenStream);
    voice.screenStream = null;
  }
  voice.receivedAudio.clear();
  voice.receivedVideo.clear();
  useVoice.setState({
    localCamera: voice.cameraStream,
    localScreen: voice.screenStream,
    sourceAudio: preserveCapture
      ? useVoice.getState().sourceAudio
      : { s: "off" },
    ...(preserveCapture
      ? {
          camera: !!voice.cameraStream || open.has("v"),
          sharing: !!voice.screenStream || open.has("s"),
        }
      : {}),
    remote: {},
  });
}

/** The call `state` shows ends, or another one takes its place. */
function closeCall(state: VoiceState): void {
  voice.peers.clear();
  voice.watchedAway.clear();
  voice.viewers.clear();
  voice.autoWatch.clear();
  voice.leftCall = leftCall(state) ?? voice.leftCall;
}

/** Leaves the seat after a failure. `lost` keeps the call to offer joining
 * it again, for a connection that failed rather than a refusal, and why. */
function rollbackSeat(error?: unknown, lost: LostCause | null = null): void {
  const state = useVoice.getState();
  const serverId = state.serverId;
  const channelId = state.channelId;
  voice.awaitingJoin = null;
  voice.republishOnJoin = false;
  closeCall(state);
  stopPeer();
  vacateSelf(serverId, channelId);
  useVoice.setState({
    ...IDLE_VOICE,
    playbackBlocked: voice.receivedAudio.playbackBlocked,
    ...(lost && serverId && channelId
      ? {
          connection: "failed" as const,
          lostCall: {
            serverId,
            channelId,
            channelName:
              state.channelName ?? translate(texts, "call.voiceChannel"),
            cause: lost,
          },
        }
      : {}),
  });
  voice.receivedAudio.applyPlayback();
  if (serverId && channelId) {
    voice.deps?.gateway.send({
      op: "sig",
      t: "l",
      s: serverId,
      c: channelId,
    });
  }
  if (error !== undefined) {
    voice.deps?.onError?.(error);
  }
  if (lost) voice.pageReturn?.follow();
}

/** Push-to-talk follows the call, the settings and the call's server: on
 * in a call with the mode chosen or where the server allows no voice
 * activity, off otherwise and where the user may not speak. */
function syncPushToTalk(): void {
  const settings = useMediaSettings.getState();
  const policy = callVoicePolicy();
  configurePushToTalk(
    useVoice.getState().status === "joined" &&
      policy.speak &&
      policy.input === "ptt"
      ? {
          key: pushToTalkBinding(settings.shortcuts),
          releaseDelay: settings.pttReleaseDelay,
        }
      : null,
  );
}

function samePolicy(a: VoicePolicy, b: VoicePolicy): boolean {
  return (
    a.speak === b.speak &&
    a.camera === b.camera &&
    a.voiceActivity === b.voiceActivity &&
    a.input === b.input
  );
}

/**
 * Holds the call to what its server allows (GEL-84), on a join and whenever
 * the server is read again (a role change reads it). Without `speak` the
 * microphone goes and the user stays muted, which the others see. Without
 * `camera` the camera goes. The server cuts the seat for either, and the
 * rebuilt one publishes neither. A right given back cuts nothing on the
 * server, and the seat's ticket still refuses it, so the seat is rebuilt
 * with a new ticket; the microphone is captured again and stays muted
 * until the user opens it.
 */
function followVoicePolicy(): void {
  const state = useVoice.getState();
  if (state.status !== "joined" || !state.serverId || !state.channelId) {
    voice.policy = null;
    return;
  }
  const policy = callVoicePolicy();
  const before = voice.policy;
  if (before && samePolicy(before, policy)) return;
  voice.policy = policy;
  syncPushToTalk();
  if (!policy.speak) {
    dropMic();
    if (!state.muted) {
      useVoice.setState({ muted: true });
      occupySelf({ ...state, muted: true });
      announceMute(state);
    }
    applyLocalAudio();
  }
  if (!policy.camera) {
    closeCameraPreview();
    stopLocalVideo("v");
  }
  const regained =
    before &&
    ((policy.speak && !before.speak) || (policy.camera && !before.camera));
  if (!regained) return;
  // The rebuilt seat captures the microphone again.
  if (policy.speak && !before.speak) voice.micCaptureJoin = -1;
  rebuildSeat();
}

/** The server cuts a seat that loses `go_live`, and one given back needs a
 * new ticket. */
function followLiveRight(): void {
  const state = useVoice.getState();
  if (state.status === "joined" && state.liveSeat === "ready" && !mayGoLive())
    useVoice.setState({ liveSeat: "outdated" });
}

/** "Neu beitreten" in the Live menu: the same call on a new seat, whose
 * ticket lets the user go live. Mute, deafen and the watched Lives stay. */
export function renewLiveSeat(): void {
  const state = useVoice.getState();
  if (state.status !== "joined" || state.liveSeat !== "outdated") return;
  useVoice.setState({ liveSeat: "renewing" });
  rebuildSeat();
}

/** Sends the microphone with the quality its channel has (GEL-158), also
 * when that changes during the call. */
function followAudioQuality(): void {
  const before = voice.audioQuality;
  const joined = useVoice.getState().status === "joined";
  voice.audioQuality = joined ? callAudioQuality() : null;
  if (!before || !voice.audioQuality) return;
  const settings = useMediaSettings.getState();
  if (
    audioBitrate(settings, before) ===
    audioBitrate(settings, voice.audioQuality)
  )
    return;
  void applySendBitrate();
  void refreshAudioCodecs();
}

/** Puts away the note of a call whose connection was lost. */
export function dismissLostCall(): void {
  if (useVoice.getState().status === "joined") return;
  useVoice.setState({ connection: "idle", lostCall: null });
}

function handleSettingsChange(prev: MediaSettings, next: MediaSettings): void {
  syncPushToTalk();
  applyLocalAudio();
  const joined = useVoice.getState().status === "joined";
  const recaptureMic =
    prev.audioInputId !== next.audioInputId ||
    prev.echoCancellation !== next.echoCancellation ||
    prev.noiseSuppression !== next.noiseSuppression ||
    prev.autoGainControl !== next.autoGainControl ||
    prev.processingMode !== next.processingMode;
  if (recaptureMic) voice.micForceBrowser = false;
  // Strong chosen again after it switched to Standard: another try.
  if (prev.processingMode !== next.processingMode) forgetStrongFallback();
  if (prev.audioInputId !== next.audioInputId) voice.micFellBack = false;
  const camChanged =
    prev.videoInputId !== next.videoInputId ||
    prev.cameraBackground !== next.cameraBackground;
  const qualityChanged =
    prev.quality !== next.quality ||
    prev.economyMode !== next.economyMode ||
    prev.processingMode !== next.processingMode;
  if (joined) {
    const connection = "voice";
    if (prev.audioInputId !== next.audioInputId) {
      noteDiagnosticEvent({
        kind: "device-change",
        connection,
        detail: "audio-input",
      });
    }
    if (prev.audioOutputId !== next.audioOutputId) {
      noteDiagnosticEvent({
        kind: "device-change",
        connection,
        detail: "audio-output",
      });
    }
    if (prev.videoInputId !== next.videoInputId) {
      noteDiagnosticEvent({
        kind: "device-change",
        connection,
        detail: "video-input",
      });
    }
  }
  const cameraProfileChanged = prev.cameraProfile !== next.cameraProfile;
  const screenProfileChanged = prev.screenProfile !== next.screenProfile;
  if (joined && recaptureMic) void refreshMic();
  else if (joined && prev.inputGain !== next.inputGain) queueInputGain();
  if (
    !recaptureMic &&
    (prev.gateAuto !== next.gateAuto ||
      prev.gateThresholdDb !== next.gateThresholdDb ||
      prev.voiceInput !== next.voiceInput)
  )
    voice.activeMicGain?.setGate(next);
  if (joined && camChanged && useVoice.getState().camera) void refreshCamera();
  if (cameraProfileChanged) void applyStreamProfile("camera");
  if (screenProfileChanged) void applyStreamProfile("screen");
  if (prev.screenMode !== next.screenMode) void applyScreenMode();
  if (
    joined &&
    (prev.videoUploadLimit !== next.videoUploadLimit ||
      prev.economyMode !== next.economyMode) &&
    voice.seat.connection
  ) {
    void voice.videoBudget.enqueue(voice.seat.connection);
  }
  if (joined && qualityChanged) {
    void applySendBitrate();
    void refreshAudioCodecs();
  }
  if (sharesSourceAudio(prev) !== sharesSourceAudio(next))
    applySourceAudioChoice();
}

async function refreshAudioCodecs(): Promise<void> {
  const connection = publishingConnection(),
    mine = voice.seat.generation;
  if (!connection) return;
  try {
    if (voice.localStream?.getAudioTracks()[0])
      await commitMicSend(connection, voice.localStream, mine);
    if (voice.seat.connection !== connection || voice.seat.generation !== mine)
      return;
    if (voice.screenStream) await publishLocal("s", voice.screenStream);
    if (voice.seat.connection !== connection || voice.seat.generation !== mine)
      return;
    applyLocalAudio();
    // A new sender starts without the cap.
    await applySendBitrate();
  } catch (error) {
    if (voice.seat.generation === mine) voice.deps?.onError?.(error);
  }
}

function occupySelf(state: {
  serverId: string | null;
  channelId: string | null;
  muted: boolean;
  testMuted: boolean;
  deafened: boolean;
}): void {
  const self = currentUserId();
  if (!self || !state.serverId || !state.channelId) return;
  applyVoiceJoin(state.serverId, self, state.channelId, {
    muted: showsMuted(state),
    deafened: state.deafened,
  });
}

function vacateSelf(serverId: string | null, channelId: string | null): void {
  const self = currentUserId();
  if (!self || !serverId || !channelId) return;
  applyVoiceLeave(serverId, self);
}

function sendFlag(
  kind: "m" | "d",
  serverId: string,
  channelId: string,
  on: boolean,
): void {
  sendSeatFrame({
    op: "sig",
    t: kind,
    s: serverId,
    c: channelId,
    on,
  });
}

/** Tells the others of the user's mute when what they see has changed since
 * `prev`: a test over a closed microphone changes nothing. */
function announceMute(prev: VoiceState): void {
  const state = useVoice.getState();
  const on = showsMuted(state);
  if (on === showsMuted(prev) || !state.serverId || !state.channelId) return;
  sendFlag("m", state.serverId, state.channelId, on);
}

/**
 * The media attempt failed, but the voice seat stays. Drop only the pubs
 * this attempt already announced, and release the camera and a Live.
 */
function retractAnnouncedMedia(): void {
  const state = useVoice.getState();
  const kinds = [...voice.announced];
  voice.announced.clear();
  const self = currentUserId();
  for (const kind of kinds) {
    if (self) setPub(self, kind, false);
    if (!state.serverId || !state.channelId) continue;
    sendSeatFrame({
      op: "sig",
      t: "u",
      s: state.serverId,
      c: state.channelId,
      k: kind,
    });
  }
  useVoice.setState({ camera: false, sharing: false });
}

/**
 * The gateway dropped pubs on detach. The tracks are still on the peer
 * connection, so announce them again. No new capture.
 */
function reannounceActive(): void {
  const state = useVoice.getState();
  if (state.status !== "joined" || !state.serverId || !state.channelId) return;
  const senders = voice.seat.connection?.senders() ?? [];
  if (senders.some((sender) => sender.track?.kind === "audio")) {
    if (hasLiveTrack(voice.localStream, "audio")) sendPub("a", true);
  }
  if (state.camera && voice.cameraStream) sendPub("v", true);
  if (state.sharing && voice.screenStream) {
    sendPub("s", true);
    voice.livePreview.announced();
    if (hasLiveTrack(voice.screenStream, "audio")) sendPub("sa", true);
  }
  announceWatches();
}

/** Tell the gateway whose Live we watch, so the room can count us (#521). */
function sendWatch(owner: string, on: boolean): void {
  const state = useVoice.getState();
  if (state.status !== "joined" || !state.serverId || !state.channelId) return;
  sendSeatFrame({
    op: "sig",
    t: "w",
    s: state.serverId,
    c: state.channelId,
    o: owner,
    k: "s",
    on,
  });
}

/** Every watch we hold, once the gateway seat stands. */
function announceWatches(): void {
  for (const [owner, kinds] of Object.entries(
    useVoice.getState().sourceSubscriptions,
  )) {
    if (kinds?.s === true) sendWatch(owner, true);
  }
}

/** The path to the media server is in doubt. Where its socket is dead, the
 * gateway's may be too. */
function probeMedia(): void {
  voice.seat.probe(() => voice.deps?.gateway.check());
}

function onTransportState(
  direction: Direction,
  state: string,
  mine: number,
): void {
  const peer = voice.seat;
  const slot = voice.seatRecoverySlot;
  if (peer.generation !== mine) return;
  if (state === "connected") {
    const timer = slot.get(direction);
    if (timer) clearTimeout(timer);
    slot.delete(direction);
    voice.seatRetry.cancel();
    voice.mediaPath = { ...voice.mediaPath, connected: true };
    if (slot.size === 0) {
      voice.heldRebuild = null;
      setConnection("connected");
    }
    noteDiagnosticEvent({
      kind: "recovery",
      connection: "voice",
      detail: `${direction}:connected`,
    });
    return;
  }
  if (state !== "failed" && state !== "disconnected") return;
  noteDiagnosticEvent({
    kind: "ice-error",
    connection: "voice",
    detail: `${direction}:${state}`,
  });
  setConnection("reconnecting");
  probeMedia();
  if (slot.has(direction)) return;
  const rebuild = () => {
    if (peer.generation === mine) scheduleSeatRebuild();
  };
  const restart = () => {
    if (peer.generation !== mine || !peer.connection) return;
    if (peer.connection.transportState(direction) === "connected") {
      slot.delete(direction);
      return;
    }
    slot.set(direction, setTimeout(rebuild, ICE_RECOVERY_DEADLINE_MS));
    // A failed restart needs no notice: the rebuild it starts is the answer.
    void peer.connection.restartIce(direction).catch(() => rebuild());
  };
  if (state === "failed") restart();
  else
    slot.set(direction, setTimeout(restart, ICE_DISCONNECTED_RESTART_DELAY_MS));
}

function onMediaFrame(frame: MediaServerFrame): void {
  if (frame.op === "result") return;
  if (frame.op !== "err") {
    voice.seat.connection?.handleEvent(frame);
    return;
  }
  logVoice("warn", "media-error", { code: frame.e });
  if (frame.e === "ice_failed") {
    noteDiagnosticEvent({
      kind: "ice-error",
      connection: "voice",
      detail: "ice_failed",
    });
    return;
  }
  if (frame.e === "update_required") {
    rollbackSeat(new Error(translate(texts, "error.update")));
    return;
  }
  if (frame.e === "unauthorized" || frame.e === "gone") {
    // `gone`: the server lost the room. `unauthorized`: the seat lost its
    // authority. Either way a new ticket decides: the endpoint's 401/403 ends
    // the call with its own message, a granted ticket rebuilds the seat.
    if (seatRevokedTooOften()) {
      rollbackSeat(new Error(lostCallMessage("seatConflict")), "seatConflict");
      return;
    }
    rebuildSeat();
    return;
  }
  if (frame.e === "unavailable") {
    if (voice.seatRetry.active) {
      stopPeer(true);
      scheduleSeatRebuild();
      return;
    }
    voice.deps?.onError?.(new Error(translate(texts, "error.unavailable")));
    retractAnnouncedMedia();
    stopPeer();
    setConnection("failed");
    return;
  }
  if (frame.e === "forbidden") {
    voice.deps?.onError?.(
      new ApiError("forbidden", 0, errorMessage("forbidden")),
    );
    return;
  }
  if (!voice.seat.accepted) {
    rollbackSeat(new MediaError(frame.e));
    return;
  }
  reportStreamOnce(frame.e);
}

/** Keeps this device's start flags for the next join in step with the call
 * (GEL-114): `muted` is the microphone choice without deafen. */
function rememberJoinFlags(muted: boolean, deafened: boolean): void {
  const stored = useMediaSettings.getState();
  if (stored.joinMuted === muted && stored.joinDeafened === deafened) return;
  stored.patch({ joinMuted: muted, joinDeafened: deafened });
}

/**
 * Join a voice channel. Local state flips first so the click feels instant;
 * the socket frame, ticket, and ICE run after. `watch`: people whose Live
 * to watch from the start ("Zuschauen" from outside the call); the media
 * connection asks for them once it stands. From outside a call the
 * microphone and headset start as this device keeps them (GEL-114);
 * `muted` closes the microphone on top. A switch keeps the call's state.
 */
export function joinVoice(input: {
  serverId: string;
  channelId: string;
  channelName: string;
  watch?: string[];
  muted?: boolean;
  /** "Hierher holen" (GEL-304): every other device of the account leaves
   * the call. Only this join frame says so, not one sent again later. */
  takeOver?: boolean;
  /** "Anrufen" (GEL-322): starts the conversation's call and rings the
   * others. Only this join frame says so, too. */
  ring?: boolean;
}): void {
  installDiagnosticsLogoutReset();
  ensureBound();
  const userId = currentUserId();
  if (!userId) return;
  voice.pageReturn?.joins();
  const prev = useVoice.getState();
  voice.soundOnJoin =
    prev.serverId !== input.serverId || prev.channelId !== input.channelId;
  unlockCallSounds();
  if (prev.status !== "joined") {
    const stored = useMediaSettings.getState();
    voice.preDeafenMuted = stored.joinMuted || input.muted === true;
    rememberJoinFlags(voice.preDeafenMuted, stored.joinDeafened);
  }
  const deafened =
    prev.status === "joined"
      ? prev.deafened
      : useMediaSettings.getState().joinDeafened;
  // Without `speak`, or in a channel where only other roles speak (GEL-92),
  // the call starts muted, and the others see it (GEL-84); the choice kept
  // for the next join stays the user's.
  const known = knownMembership(input.serverId);
  const mayspeak = voicePolicy(
    known,
    useMediaSettings.getState().voiceInput,
    channelTalk(known, input.channelId),
  ).speak;
  // The AFK channel's mute ends with it (GEL-198): the own choice is back.
  const keepsMute = prev.status === "joined" && !callInAfkChannel();
  const muted =
    (keepsMute
      ? prev.muted || prev.deafened
      : voice.preDeafenMuted || deafened) || !mayspeak;
  const testMuted = voice.microphoneTests > 0;
  setCallSoundsDeafened(deafened);
  resetDiagnostics();
  voice.streamReported = false;
  if (
    prev.status === "joined" &&
    prev.serverId &&
    prev.channelId &&
    (prev.serverId !== input.serverId || prev.channelId !== input.channelId)
  ) {
    vacateSelf(prev.serverId, prev.channelId);
    voice.deps?.gateway.send({
      op: "sig",
      t: "l",
      s: prev.serverId,
      c: prev.channelId,
    });
  }
  stopPeer();
  const self = userId;
  closeCall(prev);
  // What a moderator set holds from the start, as far as the server's
  // roster says; the gateway confirms it with the join (GEL-145).
  const moderated = voiceOf(
    useVoiceRoster.getState().byServer,
    input.serverId,
    self,
  );
  useVoice.setState({
    status: "joined",
    connection: "connecting",
    lostCall: null,
    serverId: input.serverId,
    channelId: input.channelId,
    channelName: input.channelName,
    muted,
    deafened,
    modMuted: moderated?.modMuted ?? false,
    modDeafened: moderated?.modDeafened ?? false,
    testMuted,
    cameraPreview: false,
    camera: false,
    sharing: false,
    liveSeat: mayGoLive(input.serverId) ? "ready" : "outdated",
    localCamera: null,
    localScreen: null,
    sourceSubscriptions: Object.fromEntries(
      [
        ...(input.watch ?? []),
        ...watchedBefore(voice.leftCall, input.serverId, input.channelId),
      ]
        .filter((id) => id !== self)
        .map((id) => [id, { s: true }]),
    ),
    sourceWatchSupported: false,
    liveViewModes: {},
    liveLimits: {},
    remote: {},
    participants: { [self]: { pubs: [] } },
  });
  syncMicState();
  applyVoiceJoin(input.serverId, self, input.channelId, {
    muted: muted || testMuted,
    deafened,
  });
  voice.awaitingJoin = { serverId: input.serverId, channelId: input.channelId };
  voice.deps?.gateway.send({
    op: "sig",
    t: "j",
    s: input.serverId,
    c: input.channelId,
    ...(input.takeOver ? { x: true as const } : {}),
    ...(input.ring ? { ring: true as const } : {}),
  });
  // The join frame has no mute fields. Sync flags in socket order before media work.
  if (muted || testMuted) sendFlag("m", input.serverId, input.channelId, true);
  if (deafened) sendFlag("d", input.serverId, input.channelId, true);
  voice.receivedAudio.applyPlayback();
  voice.policy = null;
  followVoicePolicy();
  voice.audioQuality = null;
  followAudioQuality();
  void startPeer(input.serverId, input.channelId);
}

export function leaveVoice(): void {
  endCall(true);
}

/** Signed out: the next account watches nothing of this one's call. */
export function forgetLeftCall(): void {
  voice.leftCall = null;
}

/** Ends the call here. `announce`: the gateway and the roster hear of it
 * from this device; a call taken over by another device lost its seat
 * already, and the gateway tells the roster. */
function endCall(announce: boolean): void {
  const state = useVoice.getState();
  const hadJoined = !voice.awaitingJoin && state.status === "joined";
  voice.soundOnJoin = false;
  stopCallSounds();
  if (hadJoined && !state.deafened) playCallSound("leaveSelf");
  setCallSoundsDeafened(false);
  const serverId = state.serverId;
  const channelId = state.channelId;
  voice.awaitingJoin = null;
  voice.republishOnJoin = false;
  closeCall(state);
  stopPeer();
  if (announce) vacateSelf(serverId, channelId);
  useVoice.setState({
    ...IDLE_VOICE,
    playbackBlocked: voice.receivedAudio.playbackBlocked,
  });
  voice.receivedAudio.applyPlayback();
  if (announce && serverId && channelId) {
    voice.deps?.gateway.send({
      op: "sig",
      t: "l",
      s: serverId,
      c: channelId,
    });
  }
}

/** Outside a call: the microphone for the next join, by the call bar's
 * rule (opening it while deafened also turns the headset back on). */
function toggleJoinMute(): void {
  const { joinMuted, joinDeafened } = useMediaSettings.getState();
  const muted = !(joinMuted || joinDeafened);
  rememberJoinFlags(muted, muted ? joinDeafened : false);
}

/** Outside a call: the headset for the next join; the microphone choice
 * comes back when it is turned on again. */
function toggleJoinDeafen(): void {
  const { joinMuted, joinDeafened } = useMediaSettings.getState();
  rememberJoinFlags(joinMuted, !joinDeafened);
}

/**
 * Mute toggles immediately; the sig frame is the sync, not the wait.
 * Unmuting while deafened also undeafens so you can hear yourself speak.
 */
export function toggleMute(): void {
  ensureBound();
  const state = useVoice.getState();
  if (state.status !== "joined" || !state.serverId || !state.channelId) {
    toggleJoinMute();
    return;
  }
  // Locked: the server does not let the user speak (GEL-84), a moderator
  // muted them (GEL-145), or the microphone test runs (GEL-170).
  if (!callMayCapture() || state.testMuted) return;
  const prevDeafened = state.deafened;
  const muted = !(state.muted || state.deafened);
  const deafened = muted ? state.deafened : false;
  if (!deafened) voice.preDeafenMuted = muted;
  useVoice.setState({ muted, deafened });
  rememberJoinFlags(voice.preDeafenMuted, deafened);
  setCallSoundsDeafened(deafened);
  playCallSound(muted ? "muteSelf" : "unmuteSelf");
  applyLocalAudio();
  occupySelf({ ...state, muted, deafened });
  announceMute(state);
  if (deafened !== prevDeafened) {
    sendFlag("d", state.serverId, state.channelId, deafened);
  }
}

/**
 * The microphone of the next join, beside "Beitreten" (GEL-114): in a call
 * that call's, which a switch keeps. In the AFK channel it is locked, and the
 * choice that comes back on leaving (GEL-198) changes instead.
 */
export function toggleStartMute(): void {
  if (!callInAfkChannel()) return toggleMute();
  const { joinMuted, joinDeafened } = useMediaSettings.getState();
  const muted = !(joinMuted || joinDeafened);
  if (useVoice.getState().deafened) toggleDeafen();
  voice.preDeafenMuted = muted;
  rememberJoinFlags(muted, false);
}

/**
 * Deafen toggles immediately. Turning it on also mutes; turning it off
 * restores the previous mute choice. The member list is updated before the server round-trip.
 */
export function toggleDeafen(): void {
  ensureBound();
  const state = useVoice.getState();
  if (state.status !== "joined" || !state.serverId || !state.channelId) {
    toggleJoinDeafen();
    return;
  }
  // Locked: a moderator deafened the user (GEL-145).
  if (state.modDeafened) return;
  const prevDeafened = state.deafened;
  const deafened = !state.deafened;
  // Without `speak` the microphone stays shut, and the user's own choice
  // stays what it was (GEL-84).
  const mayspeak = callVoicePolicy().speak;
  if (deafened && mayspeak) voice.preDeafenMuted = state.muted;
  const muted = deafened || voice.preDeafenMuted || !mayspeak;
  useVoice.setState({ muted, deafened });
  rememberJoinFlags(voice.preDeafenMuted, deafened);
  setCallSoundsDeafened(deafened);
  playCallSound(deafened ? "deafen" : "undeafen");
  applyLocalAudio();
  occupySelf({ ...state, muted, deafened });
  announceMute(state);
  if (deafened !== prevDeafened) {
    sendFlag("d", state.serverId, state.channelId, deafened);
  }
}

/**
 * GEL-170: a microphone test mutes the user for the others while it runs, in
 * a call that is on or joined meanwhile. Their own choice stays what it was
 * and applies again with the returned release, under a moderator's mute too.
 */
export function muteForMicrophoneTest(): () => void {
  const session = voice;
  session.microphoneTests += 1;
  followMicrophoneTests();
  let released = false;
  return () => {
    if (released) return;
    released = true;
    session.microphoneTests -= 1;
    followMicrophoneTests();
  };
}

function followMicrophoneTests(): void {
  const state = useVoice.getState();
  const testMuted = voice.microphoneTests > 0;
  if (state.status !== "joined" || state.testMuted === testMuted) return;
  useVoice.setState({ testMuted });
  applyLocalAudio();
  occupySelf({ ...state, testMuted });
  announceMute(state);
}

/**
 * The camera button: off at once, on through the preview (GEL-170) unless
 * this device turned that off. The preview ends in `turnCameraOn`, or in
 * `closeCameraPreview` with nothing sent.
 */
export function pressCamera(): void {
  const state = useVoice.getState();
  if (state.camera || !useMediaSettings.getState().cameraPreview) {
    toggleCamera();
    return;
  }
  if (state.status !== "joined" || !callVoicePolicy().camera) return;
  useVoice.setState({ cameraPreview: true });
}

export function closeCameraPreview(): void {
  if (useVoice.getState().cameraPreview)
    useVoice.setState({ cameraPreview: false });
}

/**
 * The local picture is immediate; publish rides the media path.
 */
export function toggleCamera(): void {
  if (useVoice.getState().camera) {
    ensureBound();
    stopLocalVideo("v");
  } else turnCameraOn();
}

/** `previewed` is the preview's open capture: it goes on air as it is, with
 * no second prompt, and belongs to the call from here on. */
export function turnCameraOn(previewed?: MediaStream): void {
  ensureBound();
  const state = useVoice.getState();
  if (state.status !== "joined" || state.camera || !callVoicePolicy().camera) {
    stopTracks(previewed ?? null);
    return;
  }
  useVoice.setState({ camera: true, cameraPreview: false });
  void startLocalVideo("v", previewed);
}

/**
 * Screen-share preview is local; SDP stays off the chat socket so the
 * message pane does not stutter when share starts.
 */
export function toggleShare(): void {
  ensureBound();
  const state = useVoice.getState();
  if (state.status !== "joined" || !state.serverId || !state.channelId) {
    return;
  }
  if (state.sharing) {
    stopLocalVideo("s");
    return;
  }
  // No picker for a Live the media server would refuse (GEL-234).
  if (state.liveSeat !== "ready") return;
  useVoice.setState({ sharing: true });
  void startLocalVideo("s");
}

export function resetVoiceForTests(): void {
  stopCallSounds();
  setCallSoundsDeafened(false);
  resetDiagnostics();
  clearSeatReconnectTimer();
  voice.pageReturn?.forget();
  stopPeer();
  resetPlaybackBoostForTests();
  const previous = renewVoiceSession();
  useVoice.setState({ ...IDLE_VOICE });
  onMediaSettingsChange(null);
  previous.unsubscribeUserVolumes?.();
  previous.unsubscribeVoicePlaces?.();
  previous.unsubscribeLiveVolumes?.();
  previous.unsubscribeLiveCauses?.();
  forgetLiveCauses();
  previous.unsubscribePushToTalk?.();
  previous.unsubscribeFilterRetry?.();
  previous.unsubscribeVoicePolicy?.();
  onPushToTalkGate(null);
  onPushToTalkKey(null);
  configurePushToTalk(null);
}

/** The module's state, for tests: what a reset leaves behind. */
export function voiceSessionForTests(): {
  current: Readonly<VoiceSession>;
  fresh: Readonly<VoiceSession>;
  epochs: readonly string[];
} {
  return { current: voice, fresh: createVoiceSession(), epochs: VOICE_EPOCHS };
}

/** A user's source subscription survives route changes and transport
 * recovery, and ends with the Live (GEL-454). */
export function toggleSourceWatch(userId: string): void {
  const state = useVoice.getState();
  if (state.status !== "joined" || userId === currentUserId()) return;
  setSourceWatch(userId, !state.sourceSubscriptions[userId]?.s, (error) =>
    voice.deps?.onError?.(error),
  );
}

/**
 * GEL-454: a Live is watched only after "Zuschauen" for that Live. When it
 * ends, its watch ends as if the viewer had stopped watching, and the
 * owner's next Live asks again. The media server and the gateway keep a
 * watch across Lives, so both hear of it.
 */
function endWatch(owner: string): void {
  voice.watchedAway.delete(owner);
  forgetLiveCauses(owner);
  const state = useVoice.getState();
  if (state.status !== "joined" || !state.sourceSubscriptions[owner]?.s) return;
  // Nobody asked for this: a refusal is logged, not shown. A media
  // connection that is not up yet sends only the watches left.
  const seated = voice.seat.isOpen() && voice.seat.accepted;
  setSourceWatch(
    owner,
    false,
    (error) =>
      logVoice("warn", "watch-end", { peer: owner, detail: String(error) }),
    seated,
  );
}

/** A Live starts in the call: watched without a click where the user chose
 * so (GEL-222). Nobody asked for it, so a refusal is logged, not shown. */
function watchNewLive(owner: string): void {
  if (!useMediaSettings.getState().autoWatchLives) return;
  if (useVoice.getState().sourceSubscriptions[owner]?.s) return;
  if (!voice.autoWatch.takes(owner)) return;
  setSourceWatch(owner, true, (error) =>
    logVoice("warn", "watch-auto", { peer: owner, detail: String(error) }),
  );
}

/** A watched Live whose owner is no longer announced in the room: it ended,
 * unless its picture still arrives (then it ends with the picture). */
function ownerAway(owner: string): void {
  if (liveArriving(owner)) voice.watchedAway.add(owner);
  else endWatch(owner);
}

/**
 * GEL-454: once a join's replay is in (it comes before the own `j`), a
 * watched Live the room does not announce ended while this client was away
 * or before it came in: the same rule as a leave.
 */
function settleWatches(participants: Record<string, VoiceParticipant>): void {
  for (const [owner, kinds] of Object.entries(
    useVoice.getState().sourceSubscriptions,
  ))
    if (kinds?.s && !participants[owner]?.pubs.includes("s")) ownerAway(owner);
}

/** Whether `owner`'s Live picture still arrives on the open media peer. A
 * closed one is rebuilt without the pictures it had. */
function liveArriving(owner: string): boolean {
  return (
    voice.seat.isOpen() &&
    voice.receivedVideo
      .get(owner)
      ?.s?.getVideoTracks()
      .some((track) => track.readyState !== "ended") === true
  );
}

/** The Live's picture ended. After its owner left the room, so did the
 * Live: a seat that comes back would have kept it. */
function liveMediaEnded(owner: string): void {
  if (voice.watchedAway.has(owner)) endWatch(owner);
}

function setSourceWatch(
  userId: string,
  on: boolean,
  onError: (error: unknown) => void,
  media = true,
): void {
  const state = useVoice.getState();
  voice.watchedAway.delete(userId);
  useVoice.setState({
    sourceSubscriptions: {
      ...state.sourceSubscriptions,
      [userId]: { ...state.sourceSubscriptions[userId], s: on },
    },
  });
  if (media && state.sourceWatchSupported)
    void voice.seat.request("w", { u: userId, k: "s", on }).catch(onError);
  // Before the join's ack there is no seat to hold it; the ack announces
  // every watch (and a refusal then would read as a refused join).
  if (!voice.awaitingJoin) sendWatch(userId, on);
  if (!on) {
    voice.autoWatch.released(userId);
    dropRemote(userId, "s");
    voice.receivedAudio.clearSourcePlayback(userId);
  } else {
    reattachReceived(userId, "s");
    voice.receivedAudio.resumeSource(userId);
  }
}

/** GEL-32: watch `userId`'s Live sharp or smooth, or as its owner set it
 * (`null`). Holds for this call. */
export function setLiveViewMode(
  userId: string,
  mode: LiveViewMode | null,
): void {
  const state = useVoice.getState();
  if (state.status !== "joined" || userId === currentUserId()) return;
  const liveViewModes = { ...state.liveViewModes };
  if (mode) liveViewModes[userId] = mode;
  else delete liveViewModes[userId];
  useVoice.setState({ liveViewModes });
  if (state.sourceWatchSupported) sendViewMode(userId, mode);
}

/** GEL-180: the media server stops sending a camera hidden here and sends
 * one shown again. The room's page hides it by the same store, so a refusal
 * costs only the bandwidth. Without a seat the next one's join says it. */
function followHiddenCameras(next: string[], prev: string[]): void {
  if (!voice.seat.isOpen() || !voice.seat.accepted) return;
  for (const userId of next)
    if (!prev.includes(userId)) sendCameraShown(userId, false);
  for (const userId of prev)
    if (!next.includes(userId)) sendCameraShown(userId, true);
}

function sendCameraShown(userId: string, on: boolean): void {
  if (userId === currentUserId()) return;
  void voice.seat
    .request("w", { u: userId, k: "v", on })
    .catch((error: unknown) =>
      logVoice("warn", "camera-hide", { peer: userId, detail: String(error) }),
    );
}

/** Best effort: without an answer the Live plays as its owner set it. */
function sendViewMode(userId: string, mode: LiveViewMode | null): void {
  void voice.seat
    .request("viewMode", { u: userId, sharp: mode ? mode === "sharp" : null })
    .catch(() => {});
}

function parseIncomingVideo(
  track: MediaStreamTrack,
): { userId: string; k: "v" | "s" } | null {
  const identity = voice.receivedIdentity.get(track);
  const parsed = identity ? { userId: identity.owner, k: identity.k } : null;
  return parsed && (parsed.k === "v" || parsed.k === "s")
    ? { userId: parsed.userId, k: parsed.k }
    : null;
}

function attachIncoming(track: MediaStreamTrack, stream: MediaStream): void {
  if (track.kind === "audio") {
    voice.receivedAudio.attachIncoming(track, stream);
    return;
  }
  const parsed = parseIncomingVideo(track);
  if (!parsed) {
    logVoice("warn", "track", { track: track.kind, detail: "untagged" });
    return;
  }
  logVoice("info", "track", { track: parsed.k, peer: parsed.userId });
  noteReceived(parsed.userId, parsed.k, stream, track);
  const state = useVoice.getState();
  if (
    parsed.k !== "v" &&
    state.sourceWatchSupported &&
    !state.sourceSubscriptions[parsed.userId]?.[parsed.k]
  )
    return;
  const current = state.remote[parsed.userId] ?? {};
  useVoice.setState({
    remote: {
      ...state.remote,
      [parsed.userId]: { ...current, [parsed.k]: stream },
    },
  });
}

/** A seat that stayed up this long counts as working again. */
const REVOCATION_CALM_MS = 30_000;
const REVOCATION_WINDOW_MS = 60_000;
const REVOCATION_LIMIT = 4;

/** Notes an unasked revocation; true for the REVOCATION_LIMIT-th within
 * REVOCATION_WINDOW_MS, when the servers disagree and rebuilding is futile. */
function seatRevokedTooOften(): boolean {
  const now = Date.now();
  const last = voice.seatRevocations.at(-1);
  if (last !== undefined && now - last >= REVOCATION_CALM_MS)
    voice.seatRevocations = [];
  voice.seatRevocations = voice.seatRevocations.filter(
    (at) => now - at < REVOCATION_WINDOW_MS,
  );
  voice.seatRevocations.push(now);
  return voice.seatRevocations.length >= REVOCATION_LIMIT;
}

/** Drops the seat's media now and builds it again with a new ticket. The
 * generation moves on so a start still in flight stops where it stands. */
function rebuildSeat(): void {
  voice.seat.generation += 1;
  stopPeer(true);
  scheduleSeatRebuild();
}

/** `now`: the way back just opened (the gateway is back), so a rebuild
 * waiting out its backoff starts at once. */
function scheduleSeatRebuild(now = false): void {
  const state = useVoice.getState();
  if (state.status !== "joined" || !state.serverId || !state.channelId) return;
  setConnection("reconnecting");
  const mine = voice.seat.generation;
  // Until the account's place is known, after the page was paused.
  if (voice.pageReturn?.holds) {
    voice.heldRebuild = mine;
    return;
  }
  voice.heldRebuild = null;
  voice.seatRetry.schedule(
    () => {
      const current = useVoice.getState();
      if (
        voice.seat.generation !== mine ||
        current.serverId !== state.serverId ||
        current.channelId !== state.channelId ||
        current.status !== "joined"
      )
        return;
      if (voice.pageReturn?.holds) {
        voice.heldRebuild = mine;
        return;
      }
      void startPeer(state.serverId!, state.channelId!, true);
    },
    () => {
      const cause = lostCause(voice.mediaPath);
      rollbackSeat(new Error(lostCallMessage(cause)), cause);
    },
    // A call that connected once is an intention: it outlasts a longer
    // loss (GEL-290). One that never connected says so soon.
    { patient: voice.mediaPath.connected, now },
  );
}

/** The browser SDK's chunk did not arrive (`sdk_load_*`): the call ends
 * with the error table's text, which says how to get back. */
function sdkLoadError(error: unknown): Error | null {
  if (
    !(error instanceof MediaError) ||
    (error.code !== "sdk_load_failed" && error.code !== "sdk_load_timeout")
  )
    return null;
  return new Error(mediaErrorMessage(error.code) ?? error.code);
}

function retryableTicketError(error: unknown): boolean {
  return (
    !(error instanceof ApiError) ||
    ["network", "timeout", "internal", "rate_limited"].includes(error.code)
  );
}

async function startPeer(
  serverId: string,
  channelId: string,
  recovering = false,
): Promise<void> {
  const mine = voice.seat.generation + 1;
  stopPeer(recovering);
  voice.seat.generation = mine;
  voice.seatStarting = mine;
  const join = voice.micJoin;
  const fetchTicket = voice.deps?.fetchTicket ?? requestMediaTicket;
  const openMedia = voice.deps?.openMedia ?? openMediaSocket;
  const getUserMedia = voice.deps?.getUserMedia ?? defaultGetUserMedia;
  let pc: MediaConnection;
  // Tests bring a connection of their own, which needs no SDK.
  if (voice.deps?.createMediaConnection === createMediaConnection)
    preloadMediaSdk();
  voice.mediaPath = { ...voice.mediaPath, signalling: null };
  const mintsLive = mayGoLive();
  try {
    const ticket = await fetchTicket(channelId);
    if (voice.seat.generation !== mine) return;
    const socket = openMedia(mediaWsUrl(ticket.media_path));
    voice.seat.bind(
      socket,
      (frame) => {
        if (voice.seat.generation === mine) onMediaFrame(frame);
      },
      () => {
        if (
          voice.seat.generation !== mine ||
          useVoice.getState().status !== "joined"
        )
          return;
        // Closed before it answered the join: the media server is silent.
        if (voice.mediaPath.signalling === null)
          voice.mediaPath = { ...voice.mediaPath, signalling: "silent" };
        scheduleSeatRebuild();
      },
    );
    const joined = await voice.seat.request("j", {
      tk: ticket.ticket,
      v: MEDIA_VERSION,
    });
    if (voice.seat.generation !== mine) return;
    voice.mediaPath = { ...voice.mediaPath, signalling: "answered" };
    // Ahead of the receive transport, so no hidden camera arrives at all.
    followHiddenCameras(hiddenCameras(), []);
    pc = makeMediaConnection(
      voice.seat,
      joined.generation,
      ticket.ice_servers ?? [],
      mine,
    );
    await pc.start(joined.routerRtpCapabilities, callMayCapture());
    if (voice.seat.generation !== mine || voice.seat.connection !== pc) return;
    voice.seatStarting = 0;
    voice.startedConnections.add(pc);
    setConnection("connected");
    useVoice.setState({
      sourceWatchSupported: true,
      liveSeat: mintsLive && mayGoLive() ? "ready" : "outdated",
    });
    for (const [userId, subscriptions] of Object.entries(
      useVoice.getState().sourceSubscriptions,
    ))
      if (subscriptions.s)
        await voice.seat.request("w", { u: userId, k: "s", on: true });
    for (const [userId, mode] of Object.entries(
      useVoice.getState().liveViewModes,
    ))
      sendViewMode(userId, mode);
    attachSeatDiagnostics(mine);
  } catch (error) {
    if (voice.seat.generation !== mine) return;
    voice.seatStarting = 0;
    if (error instanceof MediaError)
      voice.mediaPath = {
        ...voice.mediaPath,
        signalling: signallingSilent(error.code) ? "silent" : null,
      };
    if (error instanceof MediaError && error.code === "update_required") {
      rollbackSeat(new Error(translate(texts, "error.update")));
      return;
    }
    const unloaded = sdkLoadError(error);
    if (unloaded) {
      rollbackSeat(unloaded);
      return;
    }
    // `gone` on the join: the media server could not check the ticket (its
    // Redis was away), so a new ticket may pass, also on the first join.
    if (
      (recovering && retryableTicketError(error)) ||
      (error instanceof MediaError && error.code === "gone")
    ) {
      if (useVoice.getState().liveSeat === "renewing") {
        useVoice.setState({ liveSeat: "outdated" });
        voice.deps?.onError?.(new Error(translate(texts, "live.rejoinFailed")));
      }
      stopPeer(true);
      scheduleSeatRebuild();
      return;
    }
    if (!retryableTicketError(error)) {
      rollbackSeat(
        error instanceof ApiError && error.code === "blocked"
          ? joinError(error.code)
          : error,
      );
      return;
    }
    // A first join does not retry: a media server that did not answer
    // says so now, as it would after the rebuilds.
    const cause = lostCause(voice.mediaPath);
    rollbackSeat(
      cause === "serverDown" ? new Error(lostCallMessage(cause)) : error,
      cause === "serverDown" ? cause : "connectionLost",
    );
    return;
  }

  if (!callMayCapture()) {
    // Listening only (GEL-84, GEL-145): nothing to capture or send.
  } else if (hasLiveTrack(voice.localStream, "audio")) {
    try {
      await commitMicSend(pc, voice.localStream!, mine);
    } catch (error) {
      if (voice.seat.generation === mine && voice.seat.connection === pc) {
        // The rebuild publishes the microphone again; no notice for this one.
        logVoice("warn", "media-error", {
          code: error instanceof MediaError ? error.code : String(error),
        });
        stopPeer(true);
        scheduleSeatRebuild();
      }
      return;
    }
    applyLocalAudio();
    voice.announced.add("a");
    sendSeatFrame({
      op: "sig",
      t: "p",
      s: serverId,
      c: channelId,
      k: "a",
    });
    await applySendBitrate().catch(() => undefined);
  } else if (
    recovering &&
    (voice.micOvertaken || voice.micCaptureJoin !== join)
  ) {
    // A rebuild does not wait for a prompt: what it carried goes out first.
    // It also captures for a start it overtook before that start's capture.
    voice.micOvertaken = false;
    voice.micCaptureJoin = join;
    void refreshMic();
  } else if (!recovering) {
    voice.micCaptureJoin = join;
    const micRequest = ++voice.micEpoch;
    try {
      const { raw: stream, processor: insert } = await acquireMic(
        getUserMedia,
        () =>
          voice.seat.generation === mine &&
          voice.micEpoch === micRequest &&
          voice.seat.connection === pc,
      );
      const send = insert.stream;
      if (voice.seat.generation !== mine) {
        insert.dispose();
        stopTracks(stream);
        resumeOvertakenMic(join);
        return;
      }
      if (voice.micEpoch !== micRequest) {
        insert.dispose();
        stopTracks(stream);
        // A newer refreshMic owns capture; continue without this stream.
      } else {
        disableAudio(stream);
        voice.pendingMicRaw.add(stream);
        disableAudio(send);
        await enqueueAudioCommit(async () => {
          if (
            voice.seat.generation !== mine ||
            voice.micEpoch !== micRequest ||
            voice.seat.connection !== pc
          ) {
            insert?.dispose();
            stopTracks(stream);
            voice.pendingMicRaw.delete(stream);
            if (voice.seat.generation !== mine) resumeOvertakenMic(join);
            return;
          }
          if (!insert.usable()) {
            discardFailedMicCandidate(stream, insert, true);
            return;
          }
          voice.rawMicStream = stream;
          voice.localStream = send;
          voice.activeMicGain = insert;
          noteMicLive(stream);
          noteAudioProcessing(insert.info);
          voice.pendingMicRaw.delete(stream);
          send
            .getAudioTracks()
            .forEach((track) =>
              hintTrack(
                track,
                useMediaSettings.getState().processingMode === "original"
                  ? "music"
                  : "speech",
              ),
            );
          applyLocalAudio();
          await commitMicSend(pc, send, mine);
          applyLocalAudio();
          try {
            await applySendBitrate();
          } catch {
            // bitrate is best-effort
          }
          if (
            voice.seat.generation !== mine ||
            voice.activeMicGain !== insert ||
            !insert.usable()
          )
            return;
          announceMicrophone();
        });
      }
    } catch (error) {
      if (voice.seat.generation !== mine) resumeOvertakenMic(join, error);
      else reportJoinMicFailure(error);
    }
  }

  if (voice.seat.generation !== mine) return;

  // A camera the server no longer allows does not go out again (GEL-84).
  if (!callVoicePolicy().camera) stopLocalVideo("v");
  // What the connection before this one carried, and what was captured
  // while this one could not publish yet.
  const pending = useVoice.getState();
  if (pending.localCamera) {
    await publishLocal("v", pending.localCamera);
  }
  // Another source may have taken its place while the camera went out.
  if (voice.screenStream) {
    await publishLocal("s", voice.screenStream);
  }
  // A button pressed during the connect has opened its own picker or prompt,
  // and may have been switched off again while the publishes above ran.
  const wanted = useVoice.getState();
  if (
    !recovering &&
    wanted.camera &&
    !wanted.localCamera &&
    !captureOpen("v")
  ) {
    void startLocalVideo("v");
  }
  if (
    !recovering &&
    wanted.sharing &&
    !wanted.localScreen &&
    !captureOpen("s")
  ) {
    void startLocalVideo("s");
  }
}
