// The voice store: what the call UI renders. session.ts drives it and
// re-exports it; modules that session.ts uses read it from here, so they do
// not import session.ts back.

import { create } from "zustand";

import type { LiveLimit, TrackKind } from "../ws/protocol.ts";

export type SourceAudioStatus =
  "off" | "sharing" | "unavailable" | "ended" | "unsupported";

export type VoiceStatus = "idle" | "joined";
/** What the call's media connection is doing, for the call bar to say.
 * Observed only: the retry logic does not read it. `failed` outlives the
 * call it reports, until the user joins again or dismisses it. */
export type VoiceConnection =
  "idle" | "connecting" | "connected" | "reconnecting" | "failed";
/** Whether the own microphone reaches the call: captured and sending,
 * missing or refused (the call goes on listening), or held closed by
 * push-to-talk. */
export type VoiceMic = "live" | "unavailable" | "denied" | "ptt-idle";
/** Why a call lost its media for good (GEL-237): the media server did not
 * answer, it answered but no media transport ever connected, the API and
 * the media server kept disagreeing about the seat, or none of these. */
export type LostCause =
  "serverDown" | "networkBlocked" | "seatConflict" | "connectionLost";
/** The call a `failed` connection ended, to join it again. */
export type LostCall = {
  serverId: string;
  channelId: string;
  channelName: string;
  cause: LostCause;
};

/** Whether the seat's ticket lets the user go live (GEL-234). The server
 * mints `go_live` into a ticket and never adds it later: a seat that is
 * `outdated` was taken without it and needs a new one, which "Neu beitreten"
 * fetches (`renewing`). */
export type LiveSeat = "ready" | "outdated" | "renewing";

export type VoiceParticipant = {
  pubs: TrackKind[];
};

export type RemoteVideo = {
  v?: MediaStream;
  s?: MediaStream;
};

export type VoiceState = {
  status: VoiceStatus;
  connection: VoiceConnection;
  mic: VoiceMic;
  lostCall: LostCall | null;
  serverId: string | null;
  channelId: string | null;
  channelName: string | null;
  /** The user's own choice for the microphone and the headset. */
  muted: boolean;
  deafened: boolean;
  /** A moderator muted, deafened the user for everyone (GEL-145): the
   * microphone stays off and unpublished, the call silent, whatever the own
   * choice underneath, and their buttons locked. */
  modMuted: boolean;
  modDeafened: boolean;
  /** The microphone test runs (GEL-170): the others hear nothing until it
   * ends. `muted` keeps the user's own choice underneath. */
  testMuted: boolean;
  /** "Kamera einschalten" asks with a picture only the user sees; nothing is
   * on air yet (CameraPreview.tsx). */
  cameraPreview: boolean;
  camera: boolean;
  /** The own Live: a screen or window. */
  sharing: boolean;
  liveSeat: LiveSeat;
  sourceWatchSupported: boolean;
  /** The own Live's sound. */
  sourceAudio: Record<"s", SourceAudioStatus>;
  /** Whose Live plays here. */
  sourceSubscriptions: Record<string, Partial<Record<"s", boolean>>>;
  /** GEL-32: how this viewer wants someone's Live, by owner; absent follows
   * the owner's "Text scharf halten". */
  liveViewModes: Record<string, LiveViewMode>;
  /** GEL-226: what slows someone's Live down on their side, by owner. */
  liveLimits: Record<string, LiveLimit>;
  localCamera: MediaStream | null;
  localScreen: MediaStream | null;
  playbackBlocked: boolean;
  remote: Record<string, RemoteVideo>;
  participants: Record<string, VoiceParticipant>;
};

/** A viewer's choice for a Live: as its owner set it, sharp or smooth. */
export type LiveViewMode = "sharp" | "smooth";

export const IDLE_VOICE: VoiceState = {
  status: "idle",
  connection: "idle",
  mic: "live",
  lostCall: null,
  serverId: null,
  channelId: null,
  channelName: null,
  muted: false,
  deafened: false,
  modMuted: false,
  modDeafened: false,
  testMuted: false,
  cameraPreview: false,
  camera: false,
  sharing: false,
  liveSeat: "ready",
  sourceWatchSupported: false,
  sourceAudio: { s: "off" },
  sourceSubscriptions: {},
  liveViewModes: {},
  liveLimits: {},
  localCamera: null,
  localScreen: null,
  playbackBlocked: false,
  remote: {},
  participants: {},
};

export const useVoice = create<VoiceState>(() => ({ ...IDLE_VOICE }));

/** The user's mute as the others see it: their own choice, or a running
 * microphone test. A moderator's mute is announced by the server. */
export function showsMuted(
  state: Pick<VoiceState, "muted" | "testMuted">,
): boolean {
  return state.muted || state.testMuted;
}

/** A call holds the screen: joined, its sound waiting for a click, or just
 * lost and offered again. */
export function hasActiveMedia(state: VoiceState): boolean {
  return (
    state.status === "joined" ||
    state.playbackBlocked ||
    state.lostCall !== null
  );
}
