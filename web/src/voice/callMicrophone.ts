// The own microphone: capture with its processor, the switch to another
// device or gain, losing it mid-call and getting it back, and its sender.

import { translate } from "../i18n/catalog.ts";
import { diagnostics } from "../i18n/catalogs/diagnostics.ts";
import { voice as texts } from "../i18n/catalogs/voice.ts";
import {
  captureMicrophone,
  createProcessor,
  noteAudioProcessing,
  useAudioProcessing,
  type MicProcessor,
} from "./audioProcessing.ts";
import type { MediaConnection } from "./mediasoupConnection.ts";
import { noteDiagnosticEvent } from "./diagnostics.ts";
import { useMediaSettings } from "./settings.ts";
import { callMayCapture } from "./voicePolicy.ts";
import { showsMuted, useVoice } from "./voiceStore.ts";
import {
  applyLocalAudio,
  applySendBitrate,
  captureEpoch,
  currentUserId,
  defaultGetUserMedia,
  hasLiveTrack,
  hintTrack,
  logVoice,
  type RtpSender,
  sendPub,
  setPub,
  stopTracks,
  syncMicState,
  voice,
} from "./sessionState.ts";

export function disposeMicGain(): void {
  const insert = voice.activeMicGain;
  voice.activeMicGain = null;
  insert?.dispose();
  noteAudioProcessing(null);
}

export function enqueueAudioCommit(job: () => Promise<void>): Promise<void> {
  const run = voice.audioCommitChain.then(job, job);
  voice.audioCommitChain = run.then(
    () => undefined,
    () => undefined,
  );
  return run;
}

export function disableAudio(stream: MediaStream): void {
  stream.getAudioTracks().forEach((track) => {
    track.enabled = false;
  });
}

function micCurrent(
  pc: MediaConnection,
  session: number,
  request: number,
): boolean {
  return (
    voice.seat.connection === pc &&
    voice.seat.generation === session &&
    voice.micEpoch === request &&
    useVoice.getState().status === "joined"
  );
}

async function replaceSenderTrack(
  sender: RtpSender | undefined,
  track: MediaStreamTrack | null,
): Promise<void> {
  if (!sender?.replaceTrack) return;
  await sender.replaceTrack(track);
}

export async function commitMicSend(
  pc: MediaConnection,
  send: MediaStream,
  session: number,
  capture: MediaStream = voice.rawMicStream ?? send,
): Promise<"replaced" | "added" | "none"> {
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
  const track = send.getAudioTracks()[0];
  if (!track) return "none";
  if (voice.seat.connection !== pc || voice.seat.generation !== session)
    return "none";
  const existed = !!pc.sender("a");
  const state = useVoice.getState();
  await pc.publish({
    kind: "a",
    track,
    streamId: send.id,
    epoch: captureEpoch(capture),
    paused: showsMuted(state) || state.deafened || state.modMuted,
  });
  return existed ? "replaced" : "added";
}

function failedMicProcessor(owner: MicProcessor): void {
  if (voice.activeMicGain !== owner) return;
  const sender = audioSender(),
    generation = voice.seat.generation,
    failedTrack = owner.stream.getAudioTracks()[0];
  // A capture that ended under the processor is the device gone (unplugged,
  // taken away), not the processor: the next capture keeps its filters.
  const lost =
    voice.rawMicStream !== null && !hasLiveTrack(voice.rawMicStream, "audio")
      ? voice.rawMicStream
      : null;
  if (!lost) voice.micForceBrowser = true;
  disableAudio(owner.stream);
  voice.rawMicStream?.getTracks().forEach((track) => track.stop());
  owner.dispose();
  voice.activeMicGain = null;
  voice.localStream = null;
  voice.rawMicStream = null;
  if (lost) {
    voice.micFailure = "unavailable";
    syncMicState();
    noteAudioProcessing({
      ...owner.info,
      actual: null,
      message: translate(diagnostics, "processing.micLost"),
      contextState: "closed",
    });
    noteMicLost(lost);
  } else {
    noteAudioProcessing({
      ...owner.info,
      actual: null,
      message: translate(diagnostics, "processing.processorFallback"),
      contextState: "closed",
    });
    voice.deps?.onError?.(new Error(translate(texts, "mic.processorFallback")));
  }
  void enqueueAudioCommit(async () => {
    if (voice.seat.generation === generation && sender?.track === failedTrack)
      await replaceSenderTrack(sender, null).catch(() => undefined);
  }).then(() => {
    if (
      voice.seat.generation === generation &&
      useVoice.getState().status === "joined" &&
      !voice.activeMicGain
    )
      void refreshMic();
  });
}

export async function acquireMic(
  getMedia: (constraints: MediaStreamConstraints) => Promise<MediaStream>,
  current: () => boolean,
): Promise<{ raw: MediaStream; processor: MicProcessor }> {
  const owned: { processor?: MicProcessor } = {};
  const result = await captureMicrophone(
    getMedia,
    useMediaSettings.getState(),
    voice.micForceBrowser,
    () => {
      if (owned.processor) failedMicProcessor(owned.processor);
    },
    {
      current,
      acquired(raw) {
        disableAudio(raw);
        voice.pendingMicRaw.add(raw);
      },
      discarded(raw) {
        voice.pendingMicRaw.delete(raw);
      },
    },
    (info) => {
      if (owned.processor && voice.activeMicGain === owned.processor)
        noteAudioProcessing(info);
    },
  );
  owned.processor = result.processor;
  const latest = useMediaSettings.getState();
  const gain =
    voice.micForceBrowser || result.processor.nativeFallback
      ? 1
      : latest.inputGain;
  if (result.processor.stream === result.raw && gain !== 1) {
    const previous = result.processor;
    try {
      result.processor = await createProcessor(
        result.raw,
        { ...latest, inputGain: gain },
        result.processor.info.actual ?? "browser",
        () => {
          if (owned.processor) failedMicProcessor(owned.processor);
        },
        (info) => {
          if (owned.processor && voice.activeMicGain === owned.processor)
            noteAudioProcessing(info);
        },
      );
      previous.dispose();
    } catch (error) {
      result.processor.dispose();
      stopTracks(result.raw);
      voice.pendingMicRaw.delete(result.raw);
      if (current() && !voice.micForceBrowser) {
        voice.micForceBrowser = true;
        return acquireMic(getMedia, current);
      }
      throw error;
    }
  } else result.processor.setGain(gain);
  owned.processor = result.processor;
  if (!current() || !result.processor.usable()) {
    result.processor.dispose();
    stopTracks(result.raw);
    voice.pendingMicRaw.delete(result.raw);
    if (current() && !voice.micForceBrowser) {
      voice.micForceBrowser = true;
      return acquireMic(getMedia, current);
    }
    throw new Error(
      translate(diagnostics, "processing.error.cancelledOrFailed"),
    );
  }
  voice.captureEpochs.set(result.processor.stream, captureEpoch(result.raw));
  return result;
}

export function discardFailedMicCandidate(
  raw: MediaStream,
  insert: MicProcessor,
  current: boolean,
): void {
  insert.dispose();
  stopTracks(raw);
  voice.pendingMicRaw.delete(raw);
  if (current && !voice.micForceBrowser) {
    voice.micForceBrowser = true;
    voice.deps?.onError?.(
      new Error(translate(texts, "mic.processorFailedBeforeSwitch")),
    );
    void refreshMic();
  }
}

/** A refused or blocked microphone: the user's own answer, asked again
 * only when they ask for it. */
function micRefused(error: unknown): boolean {
  const name = (error as { name?: unknown } | null)?.name;
  return name === "NotAllowedError" || name === "SecurityError";
}

/** The browser's reason stays in the console; the toast says it in the
 * interface's language. */
function logMicFailure(error: unknown): void {
  logVoice("warn", "microphone", {
    detail:
      error instanceof Error
        ? `${error.name}: ${error.message}`
        : String(error),
  });
}

/** A join that goes on without a microphone. */
export function reportJoinMicFailure(error: unknown): void {
  logMicFailure(error);
  voice.micFailure = micRefused(error) ? "denied" : "unavailable";
  noteFailureInputs();
  syncMicState();
  voice.deps?.onError?.(microphoneFailure(error));
  noteAudioProcessing(null);
  const info = useAudioProcessing.getState();
  noteAudioProcessing({
    ...info,
    requested: useMediaSettings.getState().processingMode,
    message: translate(diagnostics, "processing.micFailed"),
  });
}

/** Capture again for the connection that replaced the one a microphone
 * prompt was answered for, or have the next connection do it. Only within
 * the same join: a new join asks for its own microphone. A refused prompt is
 * not asked again but reported once. */
export function resumeOvertakenMic(join: number, error?: unknown): void {
  if (
    join !== voice.micJoin ||
    useVoice.getState().status !== "joined" ||
    hasLiveTrack(voice.localStream, "audio")
  )
    return;
  if (micRefused(error)) {
    voice.micOvertaken = false;
    reportJoinMicFailure(error);
    return;
  }
  const pc = voice.seat.connection;
  if (pc && voice.startedConnections.has(pc) && voice.seat.isOpen()) {
    voice.micOvertaken = false;
    void refreshMic();
  } else voice.micOvertaken = true;
}

export function announceMicrophone(): void {
  if (voice.announced.has("a")) return;
  const { serverId, channelId } = useVoice.getState();
  if (!serverId || !channelId) return;
  const self = currentUserId();
  if (self) setPub(self, "a", true);
  voice.announced.add("a");
  voice.deps?.gateway.send({
    op: "sig",
    t: "p",
    s: serverId,
    c: channelId,
    k: "a",
  });
}

/** A capture that now sends: the call has its microphone again, and watches
 * for losing it. */
export function noteMicLive(raw: MediaStream): void {
  voice.micFailure = null;
  syncMicState();
  for (const track of raw.getAudioTracks())
    track.addEventListener("ended", () => onMicEnded(raw));
}

/** The microphone was unplugged or failed mid-call, where no processor
 * watches the capture: capture again, which takes the system default while
 * the chosen device is gone. */
function onMicEnded(raw: MediaStream): void {
  if (voice.rawMicStream !== raw || useVoice.getState().status !== "joined")
    return;
  voice.micFailure = "unavailable";
  syncMicState();
  fallBackToDefaultMic(raw);
}

function fallBackToDefaultMic(raw: MediaStream): void {
  if (voice.micLossHandled.has(raw)) return;
  noteMicLost(raw);
  void refreshMic();
}

/** Says once per capture that it is gone, and remembers to switch back. */
function noteMicLost(raw: MediaStream): void {
  if (voice.micLossHandled.has(raw)) return;
  voice.micLossHandled.add(raw);
  logVoice("warn", "microphone-lost");
  noteDiagnosticEvent({
    kind: "device-change",
    connection: "voice",
    detail: "audio-input-lost",
  });
  voice.micFellBack = useMediaSettings.getState().audioInputId !== "";
  voice.deps?.onError?.(new Error(translate(texts, "mic.lost")));
}

/** The audio inputs as one comparable value. Without permission the ids are
 * empty, and the count and groups still tell a change. */
function audioInputsKey(devices: MediaDeviceInfo[]): string {
  return devices
    .filter((device) => device.kind === "audioinput")
    .map((device) => `${device.deviceId}/${device.groupId ?? ""}`)
    .sort()
    .join(",");
}

function noteFailureInputs(): void {
  voice.micFailureInputs = null;
  const failure = voice.micFailure;
  void navigator.mediaDevices
    ?.enumerateDevices?.()
    .then((devices) => {
      if (voice.micFailure === failure)
        voice.micFailureInputs = audioInputsKey(devices);
    })
    .catch(() => undefined);
}

/** A device came or went. The chosen microphone gone: fall back as if it
 * had ended (some browsers keep the track). There (again, or for the first
 * time since joining without it): use it. With the system default chosen, a
 * new default is used, and a call without a microphone takes one that came. */
export async function onDeviceChange(): Promise<void> {
  const chosen = useMediaSettings.getState().audioInputId;
  const raw = voice.rawMicStream;
  const live = hasLiveTrack(raw, "audio");
  if (
    useVoice.getState().status !== "joined" ||
    (!live && voice.micFailure !== "unavailable")
  )
    return;
  let devices: MediaDeviceInfo[];
  try {
    devices = (await navigator.mediaDevices.enumerateDevices()).filter(
      (device) => device.kind === "audioinput",
    );
  } catch {
    return;
  }
  if (
    useVoice.getState().status !== "joined" ||
    voice.rawMicStream !== raw ||
    useMediaSettings.getState().audioInputId !== chosen
  )
    return;
  if (!live) {
    // Joined, or left, without one that works: try a microphone that is
    // there, once the inputs differ from those at the failure.
    const key = audioInputsKey(devices);
    if (devices.length === 0 || key === voice.micFailureInputs) return;
    voice.micFailureInputs = key;
    void refreshMic();
    return;
  }
  const inputs = devices.map((device) => device.deviceId);
  // Without permission the list has no ids and says nothing about the chosen one.
  if (inputs.every((id) => id === "")) return;
  const settings = raw!.getAudioTracks()[0]?.getSettings?.();
  if (!chosen) {
    // Chromium lists the default as its own entry, Firefox lists it first.
    const fallback =
      devices.find((device) => device.deviceId === "default") ?? devices[0];
    if (
      settings?.groupId &&
      fallback?.groupId &&
      fallback.groupId !== settings.groupId
    )
      void refreshMic();
    return;
  }
  const present = inputs.includes(chosen);
  // The capture names its device where the browser says: a chosen one that
  // was missing at joining is no loss when another device comes or goes.
  const using = settings?.deviceId;
  const onChosen = using ? using === chosen : !voice.micFellBack;
  if (!present && onChosen) fallBackToDefaultMic(raw!);
  else if (present && !onChosen) {
    voice.micFellBack = false;
    void refreshMic();
  }
}

/** The call goes on without the microphone: its server took `speak`
 * (GEL-84). Ends the capture, one still under way too, and what it sent. */
export function dropMic(): void {
  voice.micEpoch += 1;
  for (const raw of voice.pendingMicRaw) stopTracks(raw);
  voice.pendingMicRaw.clear();
  const raw = voice.rawMicStream;
  const send = voice.localStream;
  voice.rawMicStream = null;
  voice.localStream = null;
  voice.micFailure = null;
  disposeMicGain();
  stopTracks(send);
  stopTracks(raw);
  const connection = voice.seat.connection;
  if (connection?.sender("a"))
    void connection.closeSource("a").catch(() => undefined);
  if (voice.announced.has("a")) {
    const self = currentUserId();
    if (self) setPub(self, "a", false);
    sendPub("a", false);
  }
  syncMicState();
}

/** The user asks for the microphone again after it was missing or refused. */
export function retryMicrophone(): void {
  if (useVoice.getState().status !== "joined") return;
  void refreshMic();
}

export async function refreshMic(): Promise<void> {
  const pc = voice.seat.connection;
  if (!pc || useVoice.getState().status !== "joined") return;
  // Without `speak` the call only listens (GEL-84), and while a moderator
  // muted the user (GEL-145).
  if (!callMayCapture()) return;
  const session = voice.seat.generation;
  const join = voice.micJoin;
  const request = ++voice.micEpoch;
  const getUserMedia = voice.deps?.getUserMedia ?? defaultGetUserMedia;
  let candidate: Awaited<ReturnType<typeof acquireMic>>;
  try {
    candidate = await acquireMic(getUserMedia, () =>
      micCurrent(pc, session, request),
    );
  } catch (error) {
    // A track still sending stays until a new one replaces it. Without one
    // (a failed processor took it off the sender, or a rebuild asks again)
    // the call goes on without a microphone.
    if (micCurrent(pc, session, request)) {
      if (hasLiveTrack(voice.localStream, "audio")) {
        logMicFailure(error);
        voice.deps?.onError?.(microphoneFailure(error, "switch"));
      } else reportJoinMicFailure(error);
    } else if (voice.seat.generation !== session)
      resumeOvertakenMic(join, error);
    return;
  }
  const { raw, processor: insert } = candidate;
  const send = insert.stream;
  if (!micCurrent(pc, session, request)) {
    insert.dispose();
    stopTracks(raw);
    if (voice.seat.generation !== session) resumeOvertakenMic(join);
    return;
  }
  disableAudio(raw);
  voice.pendingMicRaw.add(raw);
  disableAudio(send);
  await enqueueAudioCommit(async () => {
    if (!micCurrent(pc, session, request)) {
      insert?.dispose();
      stopTracks(raw);
      voice.pendingMicRaw.delete(raw);
      if (voice.seat.generation !== session) resumeOvertakenMic(join);
      return;
    }
    if (!insert.usable()) {
      discardFailedMicCandidate(raw, insert, true);
      return;
    }
    const sender = audioSender();
    const previous = sender?.track ?? null;
    let outcome: "replaced" | "added" | "none";
    try {
      outcome = await commitMicSend(pc, send, session, raw);
    } catch (error) {
      insert?.dispose();
      stopTracks(raw);
      voice.pendingMicRaw.delete(raw);
      if (voice.seat.generation !== session) {
        // A rebuild closed this connection while the publish was in flight
        // (socket still open, e.g. an "unavailable" answer or ICE recovery).
        resumeOvertakenMic(join);
      } else if (
        micCurrent(pc, session, request) &&
        !hasLiveTrack(voice.localStream, "audio") &&
        !voice.seat.isOpen()
      ) {
        // The media socket just closed and its rebuild has not started yet:
        // that one asks for the microphone again.
        voice.micOvertaken = true;
      } else if (micCurrent(pc, session, request)) {
        voice.deps?.onError?.(
          error instanceof Error
            ? error
            : new Error(translate(texts, "mic.switchFailed")),
        );
      }
      return;
    }
    if (!micCurrent(pc, session, request) || !insert.usable()) {
      if (voice.seat.generation === session && voice.seat.connection === pc) {
        try {
          if (outcome === "replaced" && previous && voice.localStream) {
            await commitMicSend(pc, voice.localStream, session);
            applyLocalAudio();
          } else if (outcome === "added") await pc.closeSource("a");
        } catch {
          // seat.connection may already be tearing down
        }
      }
      discardFailedMicCandidate(raw, insert, micCurrent(pc, session, request));
      return;
    }
    const oldRaw = voice.rawMicStream;
    const oldSend = voice.localStream;
    const oldInsert = voice.activeMicGain;
    voice.rawMicStream = raw;
    voice.localStream = send;
    voice.activeMicGain = insert;
    noteMicLive(raw);
    noteAudioProcessing(insert.info);
    voice.pendingMicRaw.delete(raw);
    applyLocalAudio();
    announceMicrophone();
    try {
      await applySendBitrate();
    } catch {
      // bitrate is best-effort
    }
    oldInsert?.dispose();
    if (oldSend && oldSend !== oldRaw && oldSend !== send) {
      stopTracks(oldSend);
    }
    if (oldRaw && oldRaw !== raw) {
      stopTracks(oldRaw);
    }
  });
}

async function applyInputGain(): Promise<void> {
  await enqueueAudioCommit(async () => {
    if (
      !voice.rawMicStream ||
      useVoice.getState().status !== "joined" ||
      !voice.seat.connection
    )
      return;
    const settings = useMediaSettings.getState();
    if (
      voice.activeMicGain &&
      voice.activeMicGain.stream !== voice.rawMicStream
    ) {
      voice.activeMicGain.setGain(settings.inputGain);
      return;
    }
    if (settings.inputGain === 1) return;
    const pc = voice.seat.connection,
      raw = voice.rawMicStream,
      session = voice.seat.generation,
      request = voice.micEpoch;
    const actual = voice.activeMicGain?.info?.actual ?? "browser";
    let insert: MicProcessor | undefined;
    try {
      insert = await createProcessor(
        raw,
        settings,
        actual,
        () => {
          if (insert) failedMicProcessor(insert);
        },
        (info) => {
          if (voice.activeMicGain === insert) noteAudioProcessing(info);
        },
      );
    } catch (error) {
      voice.deps?.onError?.(error);
      return;
    }
    if (!micCurrent(pc, session, request) || !insert.usable()) {
      insert.dispose();
      if (micCurrent(pc, session, request))
        voice.deps?.onError?.(new Error(translate(texts, "mic.gainFailed")));
      return;
    }
    disableAudio(insert.stream);
    const sender = audioSender(),
      previous = sender?.track ?? null;
    try {
      await commitMicSend(pc, insert.stream, session);
    } catch (error) {
      insert.dispose();
      voice.deps?.onError?.(error);
      return;
    }
    if (!micCurrent(pc, session, request) || !insert.usable()) {
      if (voice.seat.connection === pc && voice.seat.generation === session)
        await replaceSenderTrack(sender, previous).catch(() => undefined);
      insert.dispose();
      if (micCurrent(pc, session, request))
        voice.deps?.onError?.(new Error(translate(texts, "mic.gainLost")));
      return;
    }
    // The browser's filters with gain still stand in for the chosen one.
    insert.info.standIn = voice.activeMicGain?.info.standIn ?? null;
    voice.activeMicGain?.dispose();
    voice.activeMicGain = insert;
    voice.localStream = insert.stream;
    noteAudioProcessing(insert.info);
    applyLocalAudio();
  });
}

export function queueInputGain(): void {
  void applyInputGain();
}

export function audioSender(): RtpSender | undefined {
  return voice.seat.connection?.sender("a");
}

/** The browser's own getUserMedia reasons are terse ("Requested device not
 * found"); say them in the interface's language with what follows for the
 * call: without a sending microphone it goes on without one, a failed
 * switch keeps the previous one. */
function microphoneFailure(
  error: unknown,
  after: "listen" | "switch" = "listen",
): unknown {
  const consequence = translate(
    texts,
    after === "listen" ? "mic.consequenceListen" : "mic.consequenceSwitch",
  );
  switch ((error as { name?: unknown } | null)?.name) {
    case "NotFoundError":
    case "OverconstrainedError":
      return new Error(
        translate(texts, "mic.failureNotFound", { consequence }),
      );
    case "NotAllowedError":
    case "SecurityError":
      return new Error(
        translate(texts, "mic.failureNotAllowed", { consequence }),
      );
    case "NotReadableError":
    case "AbortError":
      return new Error(
        translate(texts, "mic.failureUnavailable", { consequence }),
      );
    default:
      return error;
  }
}
