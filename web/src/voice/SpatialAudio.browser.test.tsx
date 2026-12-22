// "Räumlicher Klang" (GEL-194) in a test call: real WebRTC connections in
// Chromium, each with a tone of its own, and the level of every tone on the
// left and the right of what the speakers get.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cdp, userEvent } from "vitest/browser";

import { boostOutput, resetPlaybackBoostForTests } from "./playbackBoost.ts";
import { ReceivedAudio } from "./receivedAudio.ts";
import type { ReceivedSource } from "./mediasoupConnection.ts";
import { resetMediaSettingsForTests, useMediaSettings } from "./settings.ts";
import { resetUserVolumesForTests, useUserVolumes } from "./userVolume.ts";
import { keepVoicePlaces, placeVoices } from "./voicePlaces.ts";
import { IDLE_VOICE, useVoice } from "./voiceStore.ts";

const MIA = 500;
const BEN = 1100;
const LIVE = 1900;

let ctx: AudioContext;
let cleanup: Array<() => void> = [];
/** The elements the call plays its voices and Lives on. */
let players: HTMLAudioElement[] = [];

/** Whether this page may use the microphone. One that may not gets its own
 * WebRTC addresses as `<uuid>.local`, names only the local network resolves.
 * macOS keeps a launchd job (the merge queue) from asking it, and the
 * connections of the test call would never start. */
async function allowMicrophone(allowed: boolean): Promise<void> {
  const { targetInfo } = await cdp().send("Target.getTargetInfo");
  const { browserContextId } = targetInfo;
  if (allowed)
    await cdp().send("Browser.grantPermissions", {
      permissions: ["audioCapture"],
      browserContextId,
    });
  else await cdp().send("Browser.resetPermissions", { browserContextId });
}

/** A tone as `owner` sends it, received over a connection of its own. */
async function receive(hertz: number): Promise<MediaStreamTrack> {
  const tone = new OscillatorNode(ctx, { frequency: hertz });
  const level = new GainNode(ctx, { gain: 0.1 });
  const sent = ctx.createMediaStreamDestination();
  tone.connect(level).connect(sent);
  tone.start();
  const from = new RTCPeerConnection();
  const to = new RTCPeerConnection();
  cleanup.push(() => {
    tone.stop();
    from.close();
    to.close();
  });
  from.onicecandidate = (e) => void to.addIceCandidate(e.candidate!);
  to.onicecandidate = (e) => void from.addIceCandidate(e.candidate!);
  const track = new Promise<MediaStreamTrack>((resolve) => {
    to.ontrack = (e) => resolve(e.track);
  });
  const connected = new Promise<void>((resolve) => {
    to.onconnectionstatechange = () => {
      if (to.connectionState === "connected") resolve();
    };
  });
  from.addTrack(sent.stream.getAudioTracks()[0]!, sent.stream);
  await from.setLocalDescription();
  await to.setRemoteDescription(from.localDescription!);
  await to.setLocalDescription();
  await from.setRemoteDescription(to.localDescription!);
  await connected;
  return track;
}

/** How loud a tone is right now in one output of `from`, in dB. */
function toneLevel(from: AudioNode, output = 0): (hertz: number) => number {
  const analyser = new AnalyserNode(ctx, {
    fftSize: 8192,
    smoothingTimeConstant: 0,
  });
  from.connect(analyser, output);
  return (hertz) => {
    const bins = new Float32Array(analyser.frequencyBinCount);
    analyser.getFloatFrequencyData(bins);
    const at = Math.round((hertz * analyser.fftSize) / ctx.sampleRate);
    return Math.max(...bins.subarray(at - 3, at + 4));
  };
}

/** How loud a tone is on each side of the shared output, in dB. */
function meter() {
  const source = ctx.createMediaStreamSource(
    boostOutput()!.srcObject as MediaStream,
  );
  const sides = ctx.createChannelSplitter(2);
  source.connect(sides);
  const left = toneLevel(sides, 0);
  const right = toneLevel(sides, 1);
  return {
    left,
    /** Right over left; NaN until the tone is there on both sides. */
    balance: (hertz: number) =>
      left(hertz) > -60 && right(hertz) > -60
        ? right(hertz) - left(hertz)
        : NaN,
  };
}

describe("spatial audio in a test call", () => {
  beforeEach(async () => {
    // A click lets the page play sound.
    await userEvent.click(document.body);
    await allowMicrophone(true);
    ctx = new AudioContext();
    players = [];
    const Player = Audio;
    vi.stubGlobal("Audio", function () {
      const player = new Player();
      players.push(player);
      return player;
    });
    useVoice.setState({
      ...IDLE_VOICE,
      status: "joined",
      sourceSubscriptions: { mia: { s: true } },
    });
  });
  afterEach(async () => {
    for (const undo of cleanup) undo();
    cleanup = [];
    vi.unstubAllGlobals();
    resetPlaybackBoostForTests();
    resetMediaSettingsForTests();
    resetUserVolumesForTests();
    keepVoicePlaces([]);
    useVoice.setState({ ...IDLE_VOICE });
    await ctx.close();
    await allowMicrophone(false);
  });

  async function call() {
    const identities = new Map<MediaStreamTrack, ReceivedSource>();
    const audio = new ReceivedAudio({
      identity: (track) => identities.get(track),
      self: () => "me",
      voiceAttached: () => {},
    });
    cleanup.push(() => audio.clear());
    const join = async (owner: string, k: "a" | "sa", hertz: number) => {
      const track = await receive(hertz);
      identities.set(track, { owner, k } as ReceivedSource);
      const stream = new MediaStream([track]);
      audio.attachIncoming(track, stream);
      return stream;
    };
    return { audio, join };
  }

  it("plays each voice from its side, and a Live from the centre", async () => {
    useMediaSettings
      .getState()
      .patch({ spatialAudio: true, sourceAudioVolume: 1.5 });
    placeVoices(["mia", "ben"], { mia: -0.6, ben: 0.6 });
    const { audio, join } = await call();
    await join("mia", "a", MIA);
    const ben = await join("ben", "a", BEN);
    await join("mia", "sa", LIVE);
    const { left, balance } = meter();
    // The left, Ben's near side from the second view on, against what arrives
    // from them at that moment: a late packet makes the tone dip in both.
    const arriving = toneLevel(ctx.createMediaStreamSource(ben));
    const benVolume = () => left(BEN) - arriving(BEN);

    // 0.325 of a voice on its far side: 9.8 dB less, and never nothing.
    await expect.poll(() => balance(MIA)).toBeCloseTo(-9.8, 0);
    await expect.poll(() => balance(BEN)).toBeCloseTo(9.8, 0);
    await expect.poll(() => balance(LIVE)).toBeCloseTo(0, 0);

    // Another view: the voices change places, the Live stays.
    placeVoices(["mia", "ben"], { mia: 0.3, ben: -0.6 });
    audio.applyUserVolumes();
    await expect.poll(() => balance(MIA)).toBeCloseTo(4.4, 0);
    await expect.poll(() => balance(BEN)).toBeCloseTo(-9.8, 0);
    await expect.poll(() => balance(LIVE)).toBeCloseTo(0, 0);

    // A person's volume and mute, and deafen, as without it.
    await expect.poll(benVolume).toBeCloseTo(0, 0);
    useUserVolumes.getState().setVolume("ben", 0.5);
    audio.applyUserVolumes();
    await expect.poll(benVolume).toBeCloseTo(-6, 0);
    await expect.poll(() => balance(BEN)).toBeCloseTo(-9.8, 0);
    useUserVolumes.getState().setMuted("ben", true);
    audio.applyUserVolumes();
    await expect.poll(() => left(BEN)).toBeLessThan(-70);
    expect(left(MIA)).toBeGreaterThan(-60);
    useVoice.setState({ deafened: true });
    audio.applyPlayback();
    expect(boostOutput()!.paused).toBe(true);
    expect(
      players.filter((el) => el !== boostOutput()).every((el) => el.muted),
    ).toBe(true);
  });

  it("plays every voice on its own element while it is switched off", async () => {
    placeVoices(["mia", "ben"], { mia: -0.6, ben: 0.6 });
    const { join } = await call();
    await join("mia", "a", MIA);
    await join("ben", "a", BEN);
    expect(boostOutput()).toBeNull();
    expect(players.map(({ muted, volume }) => ({ muted, volume }))).toEqual([
      { muted: false, volume: 1 },
      { muted: false, volume: 1 },
    ]);
  });
});
