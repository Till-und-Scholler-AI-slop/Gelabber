// Who is speaking in the joined call, from audio levels the media stack
// already keeps: RTP audio levels (RFC 6464) of received microphones, and
// an analyser on the own send track. Levels never leave this page.

import { create } from "zustand";

import type { MediaSender, ReceivedSource } from "./mediasoupConnection.ts";
import { useVoice, voiceMicrophones } from "./session.ts";
import { showsMuted } from "./voiceStore.ts";
import { useMediaSettings } from "./settings.ts";
import {
  meterPercent,
  noteSilentMic,
  resetSilentMic,
  signalLevel,
} from "./silentMic.ts";

/** RMS share of full scale (about -34 dBFS) that counts as speech; the
 * readers below all report on that scale. */
export const SPEAKING_LEVEL = 0.02;
/** libwebrtc's stats `audioLevel` is the peak sample of about 100 ms, where
 * speech runs some three times its RMS. */
const PEAK_PER_RMS = 3;
/** Pauses between words shorter than this keep the indicator on. */
export const SPEAKING_HOLD_MS = 400;
/** A received level this old belongs to a source that went quiet (DTX). */
const STALE_MS = 500;
const POLL_MS = 120;
/** The decoder's level (no audio-level header extension) costs a stats
 * walk per received microphone; it is read at most this often. */
const DECODER_LEVEL_MS = 360;
/** Polls in a row without a send-track level before the analyser takes
 * over for that track. */
const SENDER_MISSES = 3;

type SpeakingState = {
  /** `serverId/channelId` of the call the levels belong to. */
  call: string | null;
  users: Readonly<Record<string, true>>;
};

const NOBODY: Readonly<Record<string, true>> = Object.freeze({});

export const useSpeakingStore = create<SpeakingState>(() => ({
  call: null,
  users: NOBODY,
}));

/** What the own microphone sends right now, 0 to 100 as a level meter shows
 * it, for the call bar's microphone; 0 outside a call and while muted. In
 * steps of five, so that a steady voice draws nothing again. */
export const useOwnLevel = create<{ level: number }>(() => ({ level: 0 }));

const LEVEL_STEP = 5;

function publishOwnLevel(rms: number): void {
  const level = Math.round(meterPercent(rms) / LEVEL_STEP) * LEVEL_STEP;
  if (useOwnLevel.getState().level !== level) useOwnLevel.setState({ level });
}

const callKey = (serverId: string, channelId: string) =>
  `${serverId}/${channelId}`;

/** Everyone speaking in this channel, if it is the joined call. */
export function useSpeakingUsers(
  serverId: string | null | undefined,
  channelId: string | null | undefined,
): Readonly<Record<string, true>> {
  return useSpeakingStore((s) =>
    serverId && channelId && s.call === callKey(serverId, channelId)
      ? s.users
      : NOBODY,
  );
}

export function useSpeaking(
  serverId: string | null | undefined,
  channelId: string | null | undefined,
  userId: string,
): boolean {
  return useSpeakingStore(
    (s) =>
      Boolean(serverId && channelId) &&
      s.call === callKey(serverId!, channelId!) &&
      s.users[userId] === true,
  );
}

type Receiver = Pick<RTCRtpReceiver, "getStats"> & {
  getSynchronizationSources?: () => RTCRtpSynchronizationSource[];
};

/** A received microphone in the browser. */
export async function receiverLevel(
  receiver: Receiver,
  now: () => { epoch: number; page: number } = clocks,
): Promise<number | null> {
  let latest: RTCRtpSynchronizationSource | undefined;
  for (const source of receiver.getSynchronizationSources?.() ?? [])
    if (
      typeof source.audioLevel === "number" &&
      (!latest || source.timestamp > latest.timestamp)
    )
      latest = source;
  const { epoch, page } = now();
  if (latest) {
    // Browsers have reported this either on the epoch or on the page clock.
    const age = Math.min(
      Math.abs(epoch - latest.timestamp),
      Math.abs(page - latest.timestamp),
    );
    return age > STALE_MS ? 0 : (latest.audioLevel ?? 0);
  }
  // Without the audio-level header extension: the decoder's own level.
  const cached = decoderLevels.get(receiver);
  if (cached && page - cached.at < DECODER_LEVEL_MS) return cached.level;
  const report = await receiver.getStats();
  let level: number | null = null;
  report.forEach((entry: { type?: string; audioLevel?: unknown }) => {
    if (entry.type === "inbound-rtp" && typeof entry.audioLevel === "number")
      level = entry.audioLevel / PEAK_PER_RMS;
  });
  decoderLevels.set(receiver, { at: page, level });
  return level;
}

const decoderLevels = new WeakMap<
  object,
  { at: number; level: number | null }
>();

function clocks() {
  const page = performance.now();
  return { epoch: performance.timeOrigin + page, page };
}

async function receivedLevel(source: ReceivedSource): Promise<number | null> {
  return source.rtpReceiver ? receiverLevel(source.rtpReceiver) : null;
}

/** The browser's level of the own send track, where it reports one. */
export async function senderLevel(
  sender: Pick<RTCRtpSender, "getStats">,
): Promise<number | null> {
  const report = await sender.getStats();
  let level: number | null = null;
  report.forEach(
    (entry: { type?: string; kind?: string; audioLevel?: unknown }) => {
      if (
        entry.type === "media-source" &&
        entry.kind === "audio" &&
        typeof entry.audioLevel === "number"
      )
        level = entry.audioLevel / PEAK_PER_RMS;
    },
  );
  return level;
}

/** The page's one audio context for measuring tracks, started with the
 * first track and closed with the call. */
class MeterContext {
  private context: AudioContext | null = null;
  /** Removes the gesture listeners while they wait to resume the context. */
  private unlisten: (() => void) | null = null;

  /** The context, made on first use; null where the page has none. */
  get(): AudioContext | null {
    if (this.context || typeof AudioContext === "undefined")
      return this.context;
    this.context = new AudioContext();
    // Runs at once where the page may play (a click to join, or an
    // active microphone in Firefox); otherwise see resumeOnGesture.
    if (this.context.state === "suspended")
      void this.context.resume().catch(() => {});
    return this.context;
  }

  running(): boolean {
    if (this.context?.state === "suspended") this.resumeOnGesture();
    return this.context?.state === "running";
  }

  /**
   * A context the autoplay policy holds back starts with the next click or
   * key press on the page, not with a resume() on every poll.
   */
  private resumeOnGesture(): void {
    if (this.unlisten || typeof window === "undefined") return;
    const resume = () => {
      this.unlisten?.();
      if (this.context?.state === "suspended")
        void this.context.resume().catch(() => {});
    };
    const options = { capture: true, passive: true } as const;
    window.addEventListener("pointerdown", resume, options);
    window.addEventListener("keydown", resume, options);
    this.unlisten = () => {
      window.removeEventListener("pointerdown", resume, options);
      window.removeEventListener("keydown", resume, options);
      this.unlisten = null;
    };
  }

  dispose(): void {
    this.unlisten?.();
    if (this.context && this.context.state !== "closed")
      void this.context.close().catch(() => {});
    this.context = null;
  }
}

/** RMS of a track of the own microphone: the send track where the browser
 * reports no level (Firefox), and the capture before Gelabber's filter and
 * gate for the silent microphone's notice (silentMic.ts). */
class TrackMeter {
  private node: MediaStreamAudioSourceNode | null = null;
  private analyser: AnalyserNode | null = null;
  private track: MediaStreamTrack | null = null;
  private samples: Float32Array<ArrayBuffer> | null = null;

  constructor(
    private readonly shared: MeterContext,
    /** Measures around the mean, so a constant offset is no signal. */
    private readonly withoutOffset = false,
  ) {}

  level(track: MediaStreamTrack): number | null {
    if (track !== this.track) this.attach(track);
    const analyser = this.analyser;
    const samples = this.samples;
    const running = this.shared.running();
    if (!this.node || !analyser || !samples || !running) return null;
    analyser.getFloatTimeDomainData(samples);
    if (this.withoutOffset) return signalLevel(samples);
    let sum = 0;
    for (const sample of samples) sum += sample * sample;
    return Math.sqrt(sum / samples.length);
  }

  private attach(track: MediaStreamTrack): void {
    this.node?.disconnect();
    this.node = null;
    this.track = track;
    try {
      const context = this.shared.get();
      if (!context) return;
      this.analyser ??= context.createAnalyser();
      this.analyser.fftSize = 1024;
      this.samples ??= new Float32Array(this.analyser.fftSize);
      this.node = context.createMediaStreamSource(new MediaStream([track]));
      // No destination: nothing is played back or sent from here.
      this.node.connect(this.analyser);
    } catch {
      this.node = null;
    }
  }

  dispose(): void {
    this.node?.disconnect();
    this.analyser?.disconnect();
    this.node = null;
    this.analyser = null;
    this.track = null;
    this.samples = null;
  }
}

/** The device a capture comes from, as far as the browser says: its id and
 * group (the system default keeps its id when the device behind it
 * changes), else the chosen one. */
function captureDevice(track: MediaStreamTrack): string {
  const settings = track.getSettings?.() ?? {};
  const id = settings.deviceId ?? useMediaSettings.getState().audioInputId;
  return `${id}/${settings.groupId ?? ""}`;
}

function pageHidden(): boolean {
  return (
    typeof document !== "undefined" && document.visibilityState === "hidden"
  );
}

/** Nobody sees who speaks on a hidden page, but a Live heard from there
 * still goes down for them (liveDucking.ts). */
function lowersLives(): boolean {
  return (
    useMediaSettings.getState().liveDucking &&
    Object.values(useVoice.getState().sourceSubscriptions).some(({ s }) => s)
  );
}

/** Polls while a call is joined; returns the stop for tests and HMR. */
export function watchSpeaking(): () => void {
  let timer: ReturnType<typeof setInterval> | null = null;
  let polling = false;
  /** Moves on with every leave and on stop: a poll from before is void. */
  let session = 0;
  let call: string | null = null;
  const lastLoud = new Map<string, number>();
  const context = new MeterContext();
  const meter = new TrackMeter(context);
  /** The capture before Gelabber's filter and gate, for the silent
   * microphone. */
  const captureMeter = new TrackMeter(context, true);
  /** The send track the browser was last asked about, and how many polls
   * in a row it reported no level for it. */
  let senderTrack: MediaStreamTrack | null = null;
  let senderMisses = 0;

  async function selfLevel(sender: MediaSender | undefined, mine: number) {
    const track = sender?.track;
    if (!track || track.readyState !== "live") return null;
    if (track !== senderTrack) {
      // A new device: ask the browser again.
      senderTrack = track;
      senderMisses = 0;
    }
    // After SENDER_MISSES polls in a row without a browser level, this track
    // stays on the analyser until the send track changes (device switch).
    if (sender.rtpSender && senderMisses < SENDER_MISSES) {
      const level = await senderLevel(sender.rtpSender).catch(() => null);
      if (level !== null) {
        senderMisses = 0;
        return level;
      }
      senderMisses++;
    }
    return session === mine ? meter.level(track) : null;
  }

  async function poll() {
    const state = useVoice.getState();
    if (state.status !== "joined" || !state.serverId || !state.channelId)
      return;
    const current = callKey(state.serverId, state.channelId);
    const mine = session;
    const { self, sender, received, capture } = voiceMicrophones();
    const levels = new Map<string, number>();
    const note = (user: string, level: number | null) => {
      if (level !== null)
        levels.set(user, Math.max(levels.get(user) ?? 0, level));
    };
    await Promise.all([
      self && !showsMuted(state) && !state.deafened
        ? selfLevel(sender, mine).then(
            (level) => note(self, level),
            () => undefined,
          )
        : undefined,
      ...received
        .filter(
          (source) =>
            source.owner !== self &&
            !source.consumer.closed &&
            !source.consumer.paused,
        )
        .map((source) =>
          receivedLevel(source).then(
            (level) => note(source.owner, level),
            () => undefined,
          ),
        ),
    ]);
    const after = useVoice.getState();
    if (
      session !== mine ||
      after.status !== "joined" ||
      after.serverId !== state.serverId ||
      after.channelId !== state.channelId
    )
      return;
    if (current !== call) {
      call = current;
      lastLoud.clear();
    }
    const now = performance.now();
    for (const [user, level] of levels)
      if (level >= SPEAKING_LEVEL) lastLoud.set(user, now);
    const silenced = showsMuted(after) || after.deafened;
    if (self && silenced) lastLoud.delete(self);
    publishOwnLevel(self && !silenced ? (levels.get(self) ?? 0) : 0);
    const users: Record<string, true> = {};
    for (const [user, at] of lastLoud) {
      if (now - at < SPEAKING_HOLD_MS) users[user] = true;
      else lastLoud.delete(user);
    }
    publish(current, users);
    if (pageHidden()) return;
    // The own microphone, open and without a signal (silentMic.ts). With
    // push-to-talk it counts while the key holds it open ("live"), and
    // waits while the key is up ("ptt-idle").
    const open =
      !showsMuted(after) &&
      !after.deafened &&
      (after.mic === "live" || after.mic === "ptt-idle");
    const live = capture?.readyState === "live" ? capture : null;
    noteSilentMic({
      now,
      level: open && live ? captureMeter.level(live) : null,
      device: live ? captureDevice(live) : null,
      open: open && live !== null,
      held: after.mic === "ptt-idle",
    });
  }

  function tick() {
    if (polling || (pageHidden() && !lowersLives())) return;
    polling = true;
    void poll()
      .catch(() => undefined)
      .finally(() => {
        polling = false;
      });
  }

  function sync() {
    const state = useVoice.getState();
    if (state.status === "joined") {
      timer ??= setInterval(tick, POLL_MS);
      return;
    }
    if (timer !== null) clearInterval(timer);
    timer = null;
    session++;
    call = null;
    lastLoud.clear();
    senderTrack = null;
    senderMisses = 0;
    meter.dispose();
    captureMeter.dispose();
    context.dispose();
    resetSilentMic();
    publish(null, NOBODY);
    publishOwnLevel(0);
  }

  const unsubscribe = useVoice.subscribe(sync);
  sync();
  return () => {
    session++;
    unsubscribe();
    if (timer !== null) clearInterval(timer);
    timer = null;
    meter.dispose();
    captureMeter.dispose();
    context.dispose();
    resetSilentMic();
    publish(null, NOBODY);
    publishOwnLevel(0);
  };
}

function publish(call: string | null, users: Record<string, true>): void {
  const state = useSpeakingStore.getState();
  const same =
    state.call === call &&
    Object.keys(state.users).length === Object.keys(users).length &&
    Object.keys(users).every((user) => state.users[user]);
  if (same) return;
  useSpeakingStore.setState({
    call,
    users: Object.keys(users).length ? users : NOBODY,
  });
}
