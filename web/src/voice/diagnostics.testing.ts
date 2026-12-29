import type { FlowStats } from "./diagnostics.ts";

/** For tests: a received voice of which nothing is measured yet. */
export const fakeFlow = (measured: Partial<FlowStats> = {}): FlowStats => ({
  direction: "recv",
  kind: "audio",
  source: "voice",
  codec: "opus",
  measuredBitrateBps: null,
  configuredMaxBitrateBps: null,
  configuredMaxFps: null,
  senderPriority: null,
  senderNetworkPriority: null,
  packetLoss: null,
  packetsLost: null,
  jitterMs: null,
  rttMs: null,
  concealedSamples: null,
  totalSamplesReceived: null,
  concealedRatio: null,
  width: null,
  height: null,
  fps: null,
  qualityLimitationReason: null,
  encoder: null,
  encoderHardware: null,
  ...measured,
});
