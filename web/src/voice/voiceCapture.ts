// The microphone of a voice message (GEL-309): the call's own capture, with
// the chosen device, gain, noise filter and input gate. A chunk of its own,
// loaded with the first recording.

import type { OpenCapture } from "../messages/voiceRecorder.ts";
import { captureMicrophone, type MicProcessor } from "./audioProcessing.ts";
import { useMediaSettings } from "./settings.ts";
import { signalLevel } from "./silentMic.ts";

/** Speech is far below full scale: this much louder fills the meter. */
const METER_GAIN = 3.5;

export const openCapture: OpenCapture = async (signal, lost) => {
  let raw: MediaStream | null = null;
  let processor: MicProcessor | null = null;
  let context: AudioContext | null = null;
  const release = () => {
    processor?.dispose();
    raw?.getTracks().forEach((track) => track.stop());
    if (context && context.state !== "closed")
      void context.close().catch(() => {});
  };
  // Also while the noise filter still loads.
  signal.addEventListener("abort", release);
  const capture = await captureMicrophone(
    (constraints) =>
      navigator.mediaDevices.getUserMedia({
        ...constraints,
        // "Original" captures stereo for calls.
        audio: { ...(constraints.audio as object), channelCount: 1 },
      }),
    useMediaSettings.getState(),
    false,
    lost,
    {
      current: () => !signal.aborted,
      acquired(stream) {
        raw = stream;
      },
      discarded() {
        raw = null;
      },
    },
  );
  processor = capture.processor;
  if (signal.aborted) {
    release();
    signal.throwIfAborted();
  }
  // At the stream's own rate: Firefox connects no other.
  const { sampleRate } = processor.info;
  context = new AudioContext(sampleRate ? { sampleRate } : undefined);
  void context.resume().catch(() => {});
  const analyser = context.createAnalyser();
  context.createMediaStreamSource(processor.stream).connect(analyser);
  const samples = new Float32Array(analyser.fftSize);
  return {
    stream: processor.stream,
    level: () => {
      analyser.getFloatTimeDomainData(samples);
      return Math.min(1, signalLevel(samples) * METER_GAIN);
    },
    release,
  };
};
