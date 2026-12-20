// Voice/video + in-app notification prefs. Persisted per browser.
// Capture quality and microphone processing are independent of bandwidth.
// No application bitrate limit unless the user explicitly selects economy/custom.
// Capture devices are the browser's own list.

import { create } from "zustand";
import type { ChannelAudioQuality } from "../servers/types.ts";
import type { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";
import { formatNumber } from "../i18n/format.ts";
import { createJSONStorage, persist } from "zustand/middleware";
import { BACKDROPS } from "./backgroundMessages.ts";
import {
  ALL_CALL_SOUND_GROUPS,
  storedCallSoundGroups,
  type CallSoundGroups,
} from "./callSoundGroups.ts";
import {
  asVoiceInputMode,
  clampReleaseDelay,
  PTT_RELEASE_DELAY_DEFAULT,
  type VoiceInputMode,
} from "./pushToTalk.ts";
import {
  asCallShortcuts,
  legacyPushToTalk,
  migratedShortcuts,
  shortcutKeys,
  type CallAction,
  type CallShortcuts,
  type ShortcutKeys,
} from "./shortcuts.ts";
import { asPreferredCodec, type PreferredCodec } from "./videoCodec.ts";

type VoiceSettingsKey = keyof typeof voiceSettings.de;

/** Explicit economy presets retained for migration; never applied by default. */
export const AUDIO_QUALITY = {
  phone: {
    bitrate: 24_000,
  },
  normal: {
    bitrate: 64_000,
  },
  high: {
    bitrate: 128_000,
  },
} as const;

export type AudioQuality = keyof typeof AUDIO_QUALITY;
/** "enhanced" is "Enhanced voice: Standard" (RNNoise), the default;
 * "strong" is "Enhanced voice: Strong" (DeepFilterNet3, GEL-28). The
 * desktop app stores the same values. */
export type AudioProcessingMode =
  "enhanced" | "strong" | "browser" | "original";
/** Each mode's name and hint, as `voiceSettings` catalog keys. */
export const AUDIO_PROCESSING = {
  enhanced: {
    label: "mode.enhanced",
    hint: "mode.enhancedHint",
  },
  strong: {
    label: "mode.strong",
    hint: "mode.strongHint",
  },
  browser: {
    label: "mode.browser",
    hint: "mode.browserHint",
  },
  original: {
    label: "mode.original",
    hint: "mode.originalHint",
  },
} as const satisfies Record<
  AudioProcessingMode,
  { label: VoiceSettingsKey; hint: VoiceSettingsKey }
>;
/** Anything unknown is Standard, as an older client reads "strong". */
export function asProcessingMode(value: unknown): AudioProcessingMode {
  return value === "strong" || value === "browser" || value === "original"
    ? value
    : "enhanced";
}
/** Standard or Strong: a noise filter of Gelabber's own in a worklet. */
export function isLocalFilter(mode: AudioProcessingMode): boolean {
  return mode === "enhanced" || mode === "strong";
}

/** Sound for a share: the user's own choice, or "auto" while they have made
 * none. */
export type SourceAudioShare = "auto" | "on" | "off";
export function asSourceAudioShare(value: unknown): SourceAudioShare {
  return value === "on" || value === "off" ? value : "auto";
}

/** Display-source music stays separate from the speech encoder. */
export const SOURCE_AUDIO_CONSTRAINTS: MediaTrackConstraints = {
  echoCancellation: false,
  noiseSuppression: false,
  autoGainControl: false,
  channelCount: 2,
};

/** What the server may push to this device (GEL-235), as
 * `POST /push/subscriptions` names it: server messages, direct messages,
 * friend and message requests, calls and Lives. */
export const PUSH_KINDS = ["server", "dm", "request", "voice"] as const;
export type PushKind = (typeof PUSH_KINDS)[number];
/** Known kinds only, each once, in their order; anything but a list: every
 * kind. */
export function asPushKinds(value: unknown): PushKind[] {
  if (!Array.isArray(value)) return [...PUSH_KINDS];
  return PUSH_KINDS.filter((kind) => value.includes(kind));
}

/** Explicit capture targets. Legacy presets remain valid for saved preferences. */
export const VIDEO_RESOLUTIONS = [480, 720, 1080, 1440, 2160] as const;
export const VIDEO_FRAME_RATES = [15, 24, 30, 45, 60] as const;
export type VideoResolution = (typeof VIDEO_RESOLUTIONS)[number];
export type VideoFrameRate = (typeof VIDEO_FRAME_RATES)[number];
type ExplicitProfileId = `${VideoResolution}p${VideoFrameRate}`;
type StreamProfile = {
  width: number;
  height: number;
  fps: number;
};
const resolutionSpecs = {
  480: { width: 854 },
  720: { width: 1280 },
  1080: { width: 1920 },
  1440: { width: 2560 },
  2160: { width: 3840 },
} as const;
export function explicitStreamProfile(
  height: VideoResolution,
  fps: VideoFrameRate,
): ExplicitProfileId {
  return `${height}p${fps}`;
}
const explicitProfiles = Object.fromEntries(
  VIDEO_RESOLUTIONS.flatMap((height) =>
    VIDEO_FRAME_RATES.map((fps) => [
      explicitStreamProfile(height, fps),
      {
        width: resolutionSpecs[height].width,
        height,
        fps,
      },
    ]),
  ),
) as Record<ExplicitProfileId, StreamProfile>;
export const STREAM_PROFILES = {
  economy: {
    width: 854,
    height: 480,
    fps: 15,
  },
  balanced: {
    width: 1280,
    height: 720,
    fps: 30,
  },
  detail: {
    width: 1920,
    height: 1080,
    fps: 30,
  },
  ...explicitProfiles,
} as const;
export type StreamProfileId = keyof typeof STREAM_PROFILES;
export type StreamKind = "camera" | "screen";

/** What is behind you in your camera's picture (GEL-184). */
export const CAMERA_BACKGROUNDS = ["off", "blur", ...BACKDROPS] as const;
export type CameraBackground = (typeof CAMERA_BACKGROUNDS)[number];
export function asCameraBackground(value: unknown): CameraBackground {
  return CAMERA_BACKGROUNDS.find((id) => id === value) ?? "off";
}
/** What a Live gives up first on a tight connection (GEL-26): "sharp"
 * keeps the resolution and lowers the frame rate, so text stays readable;
 * "smooth" keeps the frame rate and lowers the resolution. */
export type ScreenMode = "sharp" | "smooth";
/** Whether video may be encoded in hardware (GEL-190). "software" drops the
 * preference for hardware codecs; the browser has the last word. */
export type VideoEncoderMode = "auto" | "software";
export function asVideoEncoderMode(value: unknown): VideoEncoderMode {
  return value === "software" ? "software" : "auto";
}
/** How far "Live-Ton absenken" lowers the Lives (GEL-215); liveDucking.ts
 * has the decibels. */
export const DUCKING_STRENGTHS = ["light", "medium", "strong"] as const;
export type DuckingStrength = (typeof DUCKING_STRENGTHS)[number];
export function asDuckingStrength(value: unknown): DuckingStrength {
  return DUCKING_STRENGTHS.find((id) => id === value) ?? "medium";
}
/** Whether a profile change reached the live track or waits for the next one. */
export type StreamApply = "idle" | "live" | "next";

export type MediaSettings = {
  audioInputId: string;
  audioOutputId: string;
  videoInputId: string;
  echoCancellation: boolean;
  noiseSuppression: boolean;
  autoGainControl: boolean;
  /** Remote mix, 0–2. Above 1 is amplified. Mute/Deafen still win. */
  outputVolume: number;
  /** Pre-send gain, 0–2. 1 = identity (no Web Audio insert). */
  inputGain: number;
  /** Whether a share carries sound; `sharesSourceAudio` reads it. */
  sourceAudioShare: SourceAudioShare;
  /** The Tauri app's choice of application sound. Unused here, but kept, as
   * the native app imports these settings from that app's storage. */
  sourceAudioApp: string;
  /** Screen/Live audio, 0–2 like `outputVolume`. */
  sourceAudioVolume: number;
  sourceAudioMuted: boolean;
  /** Lives play quieter while someone speaks (GEL-215), by how much, and
   * whether the own speech counts. */
  liveDucking: boolean;
  liveDuckingStrength: DuckingStrength;
  liveDuckingOwn: boolean;
  /** The own Live shows a still picture to those who may join its channel
   * (GEL-222). */
  livePreview: boolean;
  /** Lives that start in the call are watched without a press (GEL-222). */
  autoWatchLives: boolean;
  /** Each voice plays from its place on the stage (GEL-194). */
  spatialAudio: boolean;
  /** A watched Live stays in a small view off the call's page (GEL-147). */
  liveFloat: boolean;
  /** The camera button shows the picture to the user first (GEL-170). */
  cameraPreview: boolean;
  cameraBackground: CameraBackground;
  /** The stage leaves out the own camera's picture (GEL-180). */
  hideOwnPicture: boolean;
  /** The stage leaves out the people without any picture (GEL-180). */
  onlyWithPicture: boolean;
  /** "Technische Angaben" on every large picture. */
  pictureStats: boolean;
  quality: AudioQuality;
  processingMode: AudioProcessingMode;
  /** Explicit bandwidth-saving option; false means no application audio/video cap. */
  economyMode: boolean;
  /** Camera capture + that sender's share of the video budget. */
  cameraProfile: StreamProfileId;
  /** Live (a display capture). */
  screenProfile: StreamProfileId;
  /** Whether a Live keeps text sharp on a tight connection ("sharp") or
   * behaves as before GEL-26 ("smooth", the default). */
  screenMode: ScreenMode;
  /** 0 = no custom limit; otherwise explicit shared video payload cap in bit/s. */
  videoUploadLimit: number;
  videoEncoder: VideoEncoderMode;
  /** The codec for the next camera or Live, where the call allows it. */
  preferredCodec: PreferredCodec;
  callSounds: boolean;
  callSoundVolume: number;
  /** Which of them, while `callSounds` is on (GEL-175). */
  callSoundGroups: CallSoundGroups;
  messageToasts: boolean;
  /** A new message of a voice channel's closed chat shows over the stage
   * for a moment (GEL-211). */
  voiceChatPreview: boolean;
  desktopNotify: boolean;
  /** A short cue with a message notification on a desktop (issue #247),
   * and with the popup of a direct message or a mention (GEL-201). */
  messageSound: boolean;
  /** The cue also for the conversation being read (GEL-201). */
  openConversationSound: boolean;
  /** The tab's title and icon also mark unread messages that nothing
   * counts (GEL-204). */
  unreadDot: boolean;
  /** Web Push to this device (GEL-235). Off keeps the browser's permission
   * and the subscription; the server sends nothing there. */
  pushEnabled: boolean;
  /** What is pushed here while `pushEnabled`. */
  pushKinds: PushKind[];
  /** Voice activity, or push-to-talk (pushToTalk.ts). */
  voiceInput: VoiceInputMode;
  /** The call's shortcuts, push-to-talk's key among them (shortcuts.ts,
   * GEL-256). Kept on this device only. */
  shortcuts: CallShortcuts;
  /** Milliseconds the microphone stays open after the key comes up. */
  pttReleaseDelay: number;
  /** Input sensitivity (GEL-27): the gate finds its threshold itself. */
  gateAuto: boolean;
  /** The threshold without `gateAuto`, in dB (`GATE_THRESHOLD_MIN`..0). */
  gateThresholdDb: number;
  /** How the next call starts (GEL-114): the microphone choice, kept apart
   * from deafen as in a call, and whether the headset is off. The call keeps
   * them up to date, so a join arrives as the last call left off. */
  joinMuted: boolean;
  joinDeafened: boolean;
};

/** The input sensitivity slider's range and start, in dB. */
export const GATE_THRESHOLD_MIN = -80;
export const GATE_THRESHOLD_MAX = 0;
export const GATE_THRESHOLD_DEFAULT = -50;
export function clampGateThreshold(value: unknown): number {
  if (typeof value !== "number" || !Number.isFinite(value))
    return GATE_THRESHOLD_DEFAULT;
  return Math.round(
    Math.min(GATE_THRESHOLD_MAX, Math.max(GATE_THRESHOLD_MIN, value)),
  );
}

export const DEFAULT_MEDIA_SETTINGS: MediaSettings = {
  audioInputId: "",
  audioOutputId: "",
  videoInputId: "",
  echoCancellation: true,
  noiseSuppression: true,
  autoGainControl: true,
  outputVolume: 1,
  inputGain: 1,
  sourceAudioShare: "auto",
  sourceAudioApp: "",
  sourceAudioVolume: 1,
  sourceAudioMuted: false,
  liveDucking: false,
  liveDuckingStrength: "medium",
  liveDuckingOwn: false,
  livePreview: false,
  autoWatchLives: false,
  spatialAudio: false,
  liveFloat: true,
  cameraPreview: true,
  cameraBackground: "off",
  hideOwnPicture: false,
  onlyWithPicture: false,
  pictureStats: false,
  quality: "normal",
  processingMode: "enhanced",
  economyMode: false,
  cameraProfile: "balanced",
  screenProfile: "balanced",
  screenMode: "smooth",
  videoUploadLimit: 0,
  videoEncoder: "auto",
  preferredCodec: "auto",
  callSounds: true,
  callSoundVolume: 0.35,
  callSoundGroups: ALL_CALL_SOUND_GROUPS,
  messageToasts: true,
  voiceChatPreview: true,
  desktopNotify: false,
  messageSound: true,
  openConversationSound: false,
  unreadDot: true,
  pushEnabled: true,
  pushKinds: [...PUSH_KINDS],
  voiceInput: "activity",
  shortcuts: {},
  pttReleaseDelay: PTT_RELEASE_DELAY_DEFAULT,
  gateAuto: true,
  gateThresholdDb: GATE_THRESHOLD_DEFAULT,
  joinMuted: false,
  joinDeafened: false,
};

type MediaSettingsState = MediaSettings & {
  /** Not persisted. Set by the live session after a profile change. */
  cameraProfileApply: StreamApply;
  screenProfileApply: StreamApply;
  patch: (partial: Partial<MediaSettings>) => void;
};

let listener: ((prev: MediaSettings, next: MediaSettings) => void) | null =
  null;

const memoryStore = new Map<string, string>();

const memoryStorage = {
  getItem: (key: string) => memoryStore.get(key) ?? null,
  setItem: (key: string, value: string) => {
    memoryStore.set(key, value);
  },
  removeItem: (key: string) => {
    memoryStore.delete(key);
  },
};

/** Browser localStorage, or an in-memory stand-in when this module loads in Node. */
function mediaStorage() {
  try {
    if (typeof localStorage !== "undefined") return localStorage;
  } catch {
    // SecurityError in some private-mode browsers.
  }
  return memoryStorage;
}

const SETTINGS_KEY = "gelabber.media";

/** What is stored: the settings, and push-to-talk's key as an app from
 * before GEL-256 reads it (shortcuts.ts legacyPushToTalk). */
type StoredMediaSettings = MediaSettings & {
  pttKey: string;
  pttKeyLabel: string;
};

const settingsStorage = createJSONStorage<StoredMediaSettings>(mediaStorage)!;

/** Session registers this so a slider change hits the live peer without reload. */
export function onMediaSettingsChange(
  fn: ((prev: MediaSettings, next: MediaSettings) => void) | null,
): void {
  listener = fn;
}

export function clampVolume(value: number): number {
  if (!Number.isFinite(value)) return 1;
  return Math.min(1, Math.max(0, value));
}

/** Highest playback volume: 400 %, amplified above 100 % and limited so
 * that a loud voice cannot clip. */
export const MAX_PLAYBACK_VOLUME = 4;

export function clampPlaybackVolume(value: number): number {
  if (!Number.isFinite(value)) return 1;
  return Math.min(MAX_PLAYBACK_VOLUME, Math.max(0, value));
}

/** Steps of a playback slider. The left half runs from 0 to 100 %, the
 * right half from 100 % to the maximum, so 100 % stays in the middle and
 * quiet levels keep their fine steps. */
export const PLAYBACK_SLIDER_MAX = 200;
const PLAYBACK_SLIDER_HALF = PLAYBACK_SLIDER_MAX / 2;

/** Where `volume` sits on a playback slider. */
export function playbackSliderPosition(volume: number): number {
  const value = clampPlaybackVolume(volume);
  return Math.round(
    value <= 1
      ? value * PLAYBACK_SLIDER_HALF
      : PLAYBACK_SLIDER_HALF +
          ((value - 1) / (MAX_PLAYBACK_VOLUME - 1)) * PLAYBACK_SLIDER_HALF,
  );
}

/** Filled share of a playback slider, for `.lr-range`'s
 * `--lr-range-value` (WebKit has no progress pseudo). */
export function playbackSliderFill(volume: number): string {
  return `${(playbackSliderPosition(volume) * 100) / PLAYBACK_SLIDER_MAX}%`;
}

/** The volume at a playback slider position, in whole percent. */
export function playbackSliderVolume(position: number): number {
  const step = Math.min(PLAYBACK_SLIDER_MAX, Math.max(0, position));
  const value =
    step <= PLAYBACK_SLIDER_HALF
      ? step / PLAYBACK_SLIDER_HALF
      : 1 +
        ((step - PLAYBACK_SLIDER_HALF) / PLAYBACK_SLIDER_HALF) *
          (MAX_PLAYBACK_VOLUME - 1);
  return Math.round(value * 100) / 100;
}

export function clampGain(value: number): number {
  if (!Number.isFinite(value)) return 1;
  return Math.min(2, Math.max(0, value));
}

export function asQuality(value: unknown): AudioQuality {
  return value === "phone" || value === "high" || value === "normal"
    ? value
    : "normal";
}

export function asStreamProfile(value: unknown): StreamProfileId {
  return typeof value === "string" && Object.hasOwn(STREAM_PROFILES, value)
    ? (value as StreamProfileId)
    : "balanced";
}

export function asScreenMode(value: unknown): ScreenMode {
  return value === "sharp" ? "sharp" : "smooth";
}

export function clampVideoUploadLimit(value: unknown): number {
  if (typeof value !== "number" || !Number.isFinite(value) || value <= 0)
    return 0;
  return Math.round(Math.min(0xffff_ffff, Math.max(1, value)));
}

/** The custom upload limit's range in Mbit/s: below 0.5 Mbit/s no usable
 * picture arrives, and 100 Mbit/s covers a 4K60 Live in H.264 with its
 * simulcast layers. Limits stored before this range keep applying. */
export const VIDEO_UPLOAD_LIMIT_MBIT = { min: 0.5, max: 100 } as const;

/** The custom upload limit field's text in Mbit/s as bit/s, or `null`
 * while it holds no accepted limit (empty, "0", "0." on the way to "0.5",
 * or outside {@link VIDEO_UPLOAD_LIMIT_MBIT}). */
export function uploadLimitFromField(text: string): number | null {
  const mbit = Number(text.trim().replace(",", "."));
  if (
    text.trim() === "" ||
    !Number.isFinite(mbit) ||
    mbit < VIDEO_UPLOAD_LIMIT_MBIT.min ||
    mbit > VIDEO_UPLOAD_LIMIT_MBIT.max
  )
    return null;
  return clampVideoUploadLimit(mbit * 1_000_000);
}

function snapshot(state: MediaSettingsState): MediaSettings {
  return {
    audioInputId: state.audioInputId,
    audioOutputId: state.audioOutputId,
    videoInputId: state.videoInputId,
    echoCancellation: state.echoCancellation,
    noiseSuppression: state.noiseSuppression,
    autoGainControl: state.autoGainControl,
    outputVolume: state.outputVolume,
    inputGain: state.inputGain,
    sourceAudioShare: state.sourceAudioShare,
    sourceAudioApp: state.sourceAudioApp,
    sourceAudioVolume: state.sourceAudioVolume,
    sourceAudioMuted: state.sourceAudioMuted,
    liveDucking: state.liveDucking,
    liveDuckingStrength: state.liveDuckingStrength,
    liveDuckingOwn: state.liveDuckingOwn,
    livePreview: state.livePreview,
    autoWatchLives: state.autoWatchLives,
    spatialAudio: state.spatialAudio,
    liveFloat: state.liveFloat,
    cameraPreview: state.cameraPreview,
    cameraBackground: state.cameraBackground,
    hideOwnPicture: state.hideOwnPicture,
    onlyWithPicture: state.onlyWithPicture,
    pictureStats: state.pictureStats,
    quality: state.quality,
    processingMode: state.processingMode,
    economyMode: state.economyMode,
    cameraProfile: state.cameraProfile,
    screenProfile: state.screenProfile,
    screenMode: state.screenMode,
    videoUploadLimit: state.videoUploadLimit,
    videoEncoder: state.videoEncoder,
    preferredCodec: state.preferredCodec,
    callSounds: state.callSounds,
    callSoundVolume: state.callSoundVolume,
    callSoundGroups: state.callSoundGroups,
    messageToasts: state.messageToasts,
    voiceChatPreview: state.voiceChatPreview,
    desktopNotify: state.desktopNotify,
    messageSound: state.messageSound,
    openConversationSound: state.openConversationSound,
    unreadDot: state.unreadDot,
    pushEnabled: state.pushEnabled,
    pushKinds: state.pushKinds,
    voiceInput: state.voiceInput,
    shortcuts: state.shortcuts,
    pttReleaseDelay: state.pttReleaseDelay,
    gateAuto: state.gateAuto,
    gateThresholdDb: state.gateThresholdDb,
    joinMuted: state.joinMuted,
    joinDeafened: state.joinDeafened,
  };
}

export const useMediaSettings = create<MediaSettingsState>()(
  persist(
    (set, get) => ({
      ...DEFAULT_MEDIA_SETTINGS,
      cameraProfileApply: "idle",
      screenProfileApply: "idle",
      patch: (partial) => {
        const prev = snapshot(get());
        set({
          audioInputId:
            partial.audioInputId !== undefined
              ? partial.audioInputId
              : prev.audioInputId,
          audioOutputId:
            partial.audioOutputId !== undefined
              ? partial.audioOutputId
              : prev.audioOutputId,
          videoInputId:
            partial.videoInputId !== undefined
              ? partial.videoInputId
              : prev.videoInputId,
          echoCancellation:
            partial.echoCancellation !== undefined
              ? partial.echoCancellation
              : prev.echoCancellation,
          noiseSuppression:
            partial.noiseSuppression !== undefined
              ? partial.noiseSuppression
              : prev.noiseSuppression,
          autoGainControl:
            partial.autoGainControl !== undefined
              ? partial.autoGainControl
              : prev.autoGainControl,
          outputVolume:
            partial.outputVolume !== undefined
              ? clampPlaybackVolume(partial.outputVolume)
              : prev.outputVolume,
          inputGain:
            partial.inputGain !== undefined
              ? clampGain(partial.inputGain)
              : prev.inputGain,
          sourceAudioShare:
            partial.sourceAudioShare !== undefined
              ? asSourceAudioShare(partial.sourceAudioShare)
              : prev.sourceAudioShare,
          sourceAudioApp: partial.sourceAudioApp ?? prev.sourceAudioApp,
          sourceAudioVolume:
            partial.sourceAudioVolume !== undefined
              ? clampPlaybackVolume(partial.sourceAudioVolume)
              : prev.sourceAudioVolume,
          sourceAudioMuted: partial.sourceAudioMuted ?? prev.sourceAudioMuted,
          liveDucking: partial.liveDucking ?? prev.liveDucking,
          liveDuckingStrength:
            partial.liveDuckingStrength ?? prev.liveDuckingStrength,
          liveDuckingOwn: partial.liveDuckingOwn ?? prev.liveDuckingOwn,
          livePreview: partial.livePreview ?? prev.livePreview,
          autoWatchLives: partial.autoWatchLives ?? prev.autoWatchLives,
          spatialAudio: partial.spatialAudio ?? prev.spatialAudio,
          liveFloat: partial.liveFloat ?? prev.liveFloat,
          cameraPreview: partial.cameraPreview ?? prev.cameraPreview,
          cameraBackground: partial.cameraBackground ?? prev.cameraBackground,
          hideOwnPicture: partial.hideOwnPicture ?? prev.hideOwnPicture,
          onlyWithPicture: partial.onlyWithPicture ?? prev.onlyWithPicture,
          pictureStats: partial.pictureStats ?? prev.pictureStats,
          quality:
            partial.quality !== undefined
              ? asQuality(partial.quality)
              : prev.quality,
          processingMode:
            partial.processingMode !== undefined
              ? asProcessingMode(partial.processingMode)
              : prev.processingMode,
          economyMode: partial.economyMode ?? prev.economyMode,
          cameraProfile:
            partial.cameraProfile !== undefined
              ? asStreamProfile(partial.cameraProfile)
              : prev.cameraProfile,
          screenProfile:
            partial.screenProfile !== undefined
              ? asStreamProfile(partial.screenProfile)
              : prev.screenProfile,
          screenMode:
            partial.screenMode !== undefined
              ? asScreenMode(partial.screenMode)
              : prev.screenMode,
          videoUploadLimit:
            partial.videoUploadLimit !== undefined
              ? clampVideoUploadLimit(partial.videoUploadLimit)
              : prev.videoUploadLimit,
          videoEncoder: partial.videoEncoder ?? prev.videoEncoder,
          preferredCodec: partial.preferredCodec ?? prev.preferredCodec,
          callSounds: partial.callSounds ?? prev.callSounds,
          callSoundVolume:
            partial.callSoundVolume !== undefined
              ? clampVolume(partial.callSoundVolume)
              : prev.callSoundVolume,
          callSoundGroups: partial.callSoundGroups ?? prev.callSoundGroups,
          messageToasts:
            partial.messageToasts !== undefined
              ? partial.messageToasts
              : prev.messageToasts,
          voiceChatPreview: partial.voiceChatPreview ?? prev.voiceChatPreview,
          desktopNotify:
            partial.desktopNotify !== undefined
              ? partial.desktopNotify
              : prev.desktopNotify,
          messageSound: partial.messageSound ?? prev.messageSound,
          openConversationSound:
            partial.openConversationSound ?? prev.openConversationSound,
          unreadDot: partial.unreadDot ?? prev.unreadDot,
          pushEnabled: partial.pushEnabled ?? prev.pushEnabled,
          pushKinds:
            partial.pushKinds !== undefined
              ? asPushKinds(partial.pushKinds)
              : prev.pushKinds,
          voiceInput:
            partial.voiceInput !== undefined
              ? asVoiceInputMode(partial.voiceInput)
              : prev.voiceInput,
          shortcuts:
            partial.shortcuts !== undefined
              ? asCallShortcuts(partial.shortcuts)
              : prev.shortcuts,
          pttReleaseDelay:
            partial.pttReleaseDelay !== undefined
              ? clampReleaseDelay(partial.pttReleaseDelay)
              : prev.pttReleaseDelay,
          gateAuto: partial.gateAuto ?? prev.gateAuto,
          gateThresholdDb:
            partial.gateThresholdDb !== undefined
              ? clampGateThreshold(partial.gateThresholdDb)
              : prev.gateThresholdDb,
          joinMuted: partial.joinMuted ?? prev.joinMuted,
          joinDeafened: partial.joinDeafened ?? prev.joinDeafened,
        });
        listener?.(prev, snapshot(get()));
      },
    }),
    {
      name: SETTINGS_KEY,
      storage: settingsStorage,
      partialize: (state): StoredMediaSettings => ({
        ...snapshot(state),
        // For an app from before GEL-256 (remove in v0.28).
        ...legacyPushToTalk(state.shortcuts),
      }),
      merge: (persisted, current) => {
        if (!persisted || typeof persisted !== "object") return current;
        const stored = persisted as Partial<StoredMediaSettings>;
        const text = (value: unknown, fallback: string) =>
          typeof value === "string" ? value : fallback;
        const flag = (value: unknown, fallback: boolean) =>
          typeof value === "boolean" ? value : fallback;
        // Every field is read on its own: a hand-edited or corrupted entry,
        // or a key this version does not know, does not reach the store.
        return {
          ...current,
          audioInputId: text(stored.audioInputId, current.audioInputId),
          audioOutputId: text(stored.audioOutputId, current.audioOutputId),
          videoInputId: text(stored.videoInputId, current.videoInputId),
          echoCancellation: flag(
            stored.echoCancellation,
            current.echoCancellation,
          ),
          noiseSuppression: flag(
            stored.noiseSuppression,
            current.noiseSuppression,
          ),
          autoGainControl: flag(
            stored.autoGainControl,
            current.autoGainControl,
          ),
          inputGain:
            typeof stored.inputGain === "number"
              ? clampGain(stored.inputGain)
              : current.inputGain,
          messageToasts: flag(stored.messageToasts, current.messageToasts),
          voiceChatPreview: flag(
            stored.voiceChatPreview,
            current.voiceChatPreview,
          ),
          desktopNotify: flag(stored.desktopNotify, current.desktopNotify),
          quality: asQuality(stored.quality),
          processingMode:
            "processingMode" in stored
              ? asProcessingMode(stored.processingMode)
              : stored.noiseSuppression === false &&
                  stored.autoGainControl === false
                ? "original"
                : "browser",
          economyMode:
            "economyMode" in stored
              ? stored.economyMode === true
              : stored.quality === "phone",
          callSounds:
            typeof stored.callSounds === "boolean" ? stored.callSounds : true,
          callSoundVolume: clampVolume(stored.callSoundVolume ?? 0.35),
          callSoundGroups: storedCallSoundGroups(stored),
          messageSound:
            typeof stored.messageSound === "boolean"
              ? stored.messageSound
              : current.messageSound,
          openConversationSound: flag(
            stored.openConversationSound,
            current.openConversationSound,
          ),
          unreadDot: flag(stored.unreadDot, current.unreadDot),
          pushEnabled: flag(stored.pushEnabled, current.pushEnabled),
          pushKinds: asPushKinds(stored.pushKinds),
          cameraProfile: asStreamProfile(
            "cameraProfile" in stored
              ? stored.cameraProfile
              : current.cameraProfile,
          ),
          screenProfile: asStreamProfile(
            "screenProfile" in stored
              ? stored.screenProfile
              : current.screenProfile,
          ),
          screenMode: asScreenMode(stored.screenMode),
          videoUploadLimit: clampVideoUploadLimit(stored.videoUploadLimit),
          videoEncoder: asVideoEncoderMode(stored.videoEncoder),
          preferredCodec: asPreferredCodec(stored.preferredCodec),
          sourceAudioShare: asSourceAudioShare(stored.sourceAudioShare),
          sourceAudioApp:
            typeof stored.sourceAudioApp === "string"
              ? stored.sourceAudioApp
              : "",
          outputVolume: clampPlaybackVolume(stored.outputVolume ?? 1),
          sourceAudioVolume: clampPlaybackVolume(stored.sourceAudioVolume ?? 1),
          sourceAudioMuted: stored.sourceAudioMuted === true,
          liveDucking: stored.liveDucking === true,
          liveDuckingStrength: asDuckingStrength(stored.liveDuckingStrength),
          liveDuckingOwn: stored.liveDuckingOwn === true,
          livePreview: stored.livePreview === true,
          autoWatchLives: stored.autoWatchLives === true,
          spatialAudio: stored.spatialAudio === true,
          liveFloat: flag(stored.liveFloat, current.liveFloat),
          cameraPreview: flag(stored.cameraPreview, current.cameraPreview),
          cameraBackground: asCameraBackground(stored.cameraBackground),
          hideOwnPicture: stored.hideOwnPicture === true,
          onlyWithPicture: stored.onlyWithPicture === true,
          pictureStats: stored.pictureStats === true,
          voiceInput: asVoiceInputMode(stored.voiceInput),
          shortcuts: migratedShortcuts(stored),
          pttReleaseDelay: clampReleaseDelay(
            stored.pttReleaseDelay ?? PTT_RELEASE_DELAY_DEFAULT,
          ),
          gateAuto: flag(stored.gateAuto, current.gateAuto),
          gateThresholdDb: clampGateThreshold(stored.gateThresholdDb),
          joinMuted: flag(stored.joinMuted, current.joinMuted),
          joinDeafened: flag(stored.joinDeafened, current.joinDeafened),
          cameraProfileApply: current.cameraProfileApply,
          screenProfileApply: current.screenProfileApply,
        };
      },
    },
  ),
);

/** What a voice channel's audio quality lets the microphone send (GEL-158);
 * `null`: as without one. */
const CHANNEL_BITRATE: Record<ChannelAudioQuality, number | null> = {
  standard: null,
  high: 192_000,
  music: 256_000,
};

/** The microphone's cap in a channel of `channelQuality`: economy mode caps
 * lower, and "Original / Musik" sends its own rate everywhere. */
export function audioBitrate(
  settings: Pick<
    MediaSettings,
    "economyMode" | "quality" | "processingMode"
  > = useMediaSettings.getState(),
  channelQuality: ChannelAudioQuality = "standard",
): number | null {
  if (settings.economyMode) return AUDIO_QUALITY[settings.quality].bitrate;
  return settings.processingMode === "original"
    ? null
    : CHANNEL_BITRATE[channelQuality];
}
export function sourceAudioBitrate(
  settings: Pick<MediaSettings, "economyMode"> = useMediaSettings.getState(),
): number | null {
  return settings.economyMode ? 128_000 : null;
}

/** Whether a Live carries sound: only when the user asked for it. A browser
 * captures whatever its picker hands over, the call included. */
export function sharesSourceAudio(
  settings: Pick<
    MediaSettings,
    "sourceAudioShare"
  > = useMediaSettings.getState(),
): boolean {
  return settings.sourceAudioShare === "on";
}

/** What the switch stores. Here "auto" is off, so off stays "auto": no
 * choice to remember. */
export function sourceAudioChoice(on: boolean): SourceAudioShare {
  return on ? "on" : "auto";
}

/** What "Auf Standard zurücksetzen" resets (GEL-190): what the Audio and
 * Video pages hold. Kept are the chosen devices, push-to-talk, the call's
 * shortcuts and the camera background, as a reset must not open a
 * microphone that a key keeps closed nor show the room behind someone whose
 * camera runs. */
const RESET: Record<keyof MediaSettings, boolean> = {
  audioInputId: false,
  audioOutputId: false,
  videoInputId: false,
  echoCancellation: true,
  noiseSuppression: true,
  autoGainControl: true,
  outputVolume: true,
  inputGain: true,
  sourceAudioShare: true,
  sourceAudioApp: false,
  sourceAudioVolume: true,
  sourceAudioMuted: true,
  liveFloat: true,
  liveDucking: true,
  liveDuckingStrength: true,
  liveDuckingOwn: true,
  livePreview: true,
  autoWatchLives: true,
  spatialAudio: true,
  quality: true,
  processingMode: true,
  economyMode: true,
  cameraProfile: true,
  cameraPreview: true,
  cameraBackground: false,
  hideOwnPicture: false,
  onlyWithPicture: false,
  pictureStats: false,
  screenProfile: true,
  screenMode: true,
  videoUploadLimit: true,
  videoEncoder: true,
  preferredCodec: true,
  callSounds: true,
  callSoundVolume: true,
  callSoundGroups: true,
  messageToasts: false,
  voiceChatPreview: false,
  desktopNotify: false,
  messageSound: false,
  openConversationSound: false,
  unreadDot: false,
  pushEnabled: false,
  pushKinds: false,
  voiceInput: false,
  shortcuts: false,
  pttReleaseDelay: false,
  gateAuto: true,
  gateThresholdDb: true,
  joinMuted: false,
  joinDeafened: false,
};

/** The audio and video settings of this device back to their defaults. The
 * volumes of individual people and of their Lives are kept elsewhere and
 * stay. */
export function resetAudioVideoSettings(): void {
  useMediaSettings
    .getState()
    .patch(
      Object.fromEntries(
        Object.entries(DEFAULT_MEDIA_SETTINGS).filter(
          ([key]) => RESET[key as keyof MediaSettings],
        ),
      ),
    );
}

export function resetMediaSettingsForTests(): void {
  useMediaSettings.setState({
    ...DEFAULT_MEDIA_SETTINGS,
    cameraProfileApply: "idle",
    screenProfileApply: "idle",
  });
}

export function noteStreamProfileApply(
  kind: StreamKind,
  apply: StreamApply,
): void {
  if (kind === "camera") {
    useMediaSettings.setState({ cameraProfileApply: apply });
    return;
  }
  useMediaSettings.setState({ screenProfileApply: apply });
}

export function micConstraints(
  settings: MediaSettings = useMediaSettings.getState(),
  mode = settings.processingMode,
): MediaTrackConstraints {
  return {
    echoCancellation: settings.echoCancellation,
    noiseSuppression: mode === "browser" && settings.noiseSuppression,
    autoGainControl: mode !== "original" && settings.autoGainControl,
    channelCount: mode === "original" ? { ideal: 2 } : 1,
    sampleRate: { ideal: 48_000 },
    ...(settings.audioInputId
      ? { deviceId: { ideal: settings.audioInputId } }
      : {}),
  };
}

/** Shared video pool only when the user explicitly enables economy. */
export const VIDEO_SEND_BUDGET = 2_500_000;
export const VIDEO_MAX_FPS = 60;

const BALANCED_CAMERA: MediaTrackConstraints = {
  width: { ideal: 1280, max: 1920 },
  height: { ideal: 720, max: 1080 },
  frameRate: { ideal: 30, max: 30 },
};

const BALANCED_DISPLAY: MediaTrackConstraints = {
  width: { max: 1920 },
  height: { max: 1080 },
  frameRate: { ideal: 15, max: 30 },
};

export function streamProfileFps(profile: StreamProfileId): number {
  return Math.min(VIDEO_MAX_FPS, STREAM_PROFILES[profile].fps);
}

/** Capture target for a profile. Balanced keeps the previous safe constraints. */
export function videoConstraintsFor(
  kind: StreamKind,
  profile: StreamProfileId,
): MediaTrackConstraints {
  if (profile === "balanced") {
    return kind === "camera" ? { ...BALANCED_CAMERA } : { ...BALANCED_DISPLAY };
  }
  const spec = STREAM_PROFILES[profile];
  const fps = streamProfileFps(profile);
  return {
    width: { ideal: spec.width, max: spec.width },
    height: { ideal: spec.height, max: spec.height },
    frameRate: { ideal: fps, max: fps },
  };
}

export type StreamEstimate = {
  resolution: string;
  fps: string;
  maxBitrate: number | null;
};

/** What the settings UI shows — same numbers the capturer and sender use. */
export function streamEstimate(
  kind: StreamKind,
  profile: StreamProfileId,
): StreamEstimate {
  const spec = STREAM_PROFILES[profile];
  if (profile === "balanced" && kind === "camera") {
    return {
      resolution: "720p ideal, max. 1080p",
      fps: "30 FPS",
      maxBitrate: null,
    };
  }
  if (profile === "balanced" && kind === "screen") {
    return {
      resolution: "max. 1080p",
      fps: "15 FPS ideal, max. 30",
      maxBitrate: null,
    };
  }
  return {
    resolution: spec.height === 2160 ? "4K (2160p)" : `${spec.height}p`,
    fps: `${spec.fps} FPS`,
    maxBitrate: null,
  };
}

export function formatVideoBitrate(bitsPerSecond: number): string {
  const rounded = Math.round((bitsPerSecond / 1_000_000) * 10) / 10;
  const text = formatNumber(rounded, {
    maximumFractionDigits: 1,
    useGrouping: false,
  });
  return `${text} Mbit/s`;
}

/** Explicit limits only. Capture profiles determine resolution/FPS, not bitrate. */
export function allocateVideoBitrates(
  profiles: readonly StreamProfileId[],
  uploadLimit = 0,
  economyMode = false,
): Array<number | null> {
  if (profiles.length === 0) return [];
  const pool =
    clampVideoUploadLimit(uploadLimit) || (economyMode ? VIDEO_SEND_BUDGET : 0);
  if (!pool) return profiles.map(() => null);
  const weights = profiles.map(
    (id) =>
      STREAM_PROFILES[asStreamProfile(id)].width *
      STREAM_PROFILES[asStreamProfile(id)].height *
      STREAM_PROFILES[asStreamProfile(id)].fps,
  );
  const sum = weights.reduce((total, value) => total + value, 0);
  return weights.map((weight) =>
    Math.max(1, Math.floor((pool * weight) / sum)),
  );
}

export function videoSendBudget(
  settings: Pick<
    MediaSettings,
    "cameraProfile" | "screenProfile" | "videoUploadLimit"
  > &
    Partial<Pick<MediaSettings, "economyMode">>,
): number | null {
  return (
    clampVideoUploadLimit(settings.videoUploadLimit) ||
    (settings.economyMode ? VIDEO_SEND_BUDGET : null)
  );
}

export function isOverconstrainedError(error: unknown): boolean {
  if (!error || typeof error !== "object") return false;
  const name = (error as { name?: string }).name;
  return (
    name === "OverconstrainedError" || name === "ConstraintNotSatisfiedError"
  );
}

/**
 * Steps to try when the browser rejects a capture constraint. Camera can
 * walk all the way to an unconstrained track (permission is already granted).
 * Screen share retries at most once so a rejected profile does not stack
 * display pickers.
 */
export function videoConstraintLadder(
  kind: StreamKind,
  profile: StreamProfileId,
  deviceId = "",
): MediaTrackConstraints[] {
  const order: StreamProfileId[] =
    kind === "camera"
      ? profile === "economy"
        ? ["economy"]
        : profile === "balanced"
          ? ["balanced", "economy"]
          : [profile, "balanced", "economy"]
      : profile === "balanced"
        ? ["balanced"]
        : [profile, "balanced"];
  const steps = order.map((id) =>
    withDevice(
      videoConstraintsFor(kind, id),
      kind === "camera" ? deviceId : "",
    ),
  );
  if (kind === "camera") {
    steps.push(withDevice({}, deviceId));
  }
  return steps;
}

function withDevice(
  constraints: MediaTrackConstraints,
  deviceId: string,
): MediaTrackConstraints {
  if (!deviceId) return constraints;
  return { ...constraints, deviceId: { ideal: deviceId } };
}

export function displayConstraints(): MediaTrackConstraints {
  return videoConstraintsFor(
    "screen",
    useMediaSettings.getState().screenProfile,
  );
}

export function cameraConstraints(): MediaTrackConstraints {
  const settings = useMediaSettings.getState();
  return withDevice(
    videoConstraintsFor("camera", settings.cameraProfile),
    settings.videoInputId,
  );
}

export type DeviceOption = { id: string; label: string };

export type DeviceList = {
  audioinput: DeviceOption[];
  audiooutput: DeviceOption[];
  videoinput: DeviceOption[];
};

export async function listMediaDevices(): Promise<DeviceList> {
  const empty: DeviceList = { audioinput: [], audiooutput: [], videoinput: [] };
  if (
    typeof navigator === "undefined" ||
    !navigator.mediaDevices?.enumerateDevices
  ) {
    return empty;
  }
  const devices = await navigator.mediaDevices.enumerateDevices();
  const out: DeviceList = { audioinput: [], audiooutput: [], videoinput: [] };
  for (const device of devices) {
    if (
      device.kind !== "audioinput" &&
      device.kind !== "audiooutput" &&
      device.kind !== "videoinput"
    ) {
      continue;
    }
    if (!device.deviceId) continue;
    out[device.kind].push({
      id: device.deviceId,
      label: device.label || device.deviceId,
    });
  }
  return out;
}

/** An action's keys for the settings, its button's tooltip and
 * `aria-keyshortcuts`; null while it has none. */
export function useCallShortcut(action: CallAction): ShortcutKeys | null {
  const shortcuts = useMediaSettings((s) => s.shortcuts);
  return shortcutKeys(action, shortcuts);
}

/** The keys push-to-talk holds, as the settings name them; `null` while
 * push-to-talk is off or has no key. */
export function usePushToTalkKeyName(): string | null {
  return useMediaSettings((s) =>
    s.voiceInput === "ptt"
      ? (shortcutKeys("pushToTalk", s.shortcuts)?.text ?? null)
      : null,
  );
}
