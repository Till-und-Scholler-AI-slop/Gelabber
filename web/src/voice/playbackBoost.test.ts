import { afterEach, describe, expect, it, vi } from "vitest";
import {
  boost,
  boostOutput,
  isBoosted,
  panGains,
  releaseBoost,
  resetPlaybackBoostForTests,
  startBoostOutput,
} from "./playbackBoost.ts";

class FakeParam {
  value = 1;
  /** The time constants of the glides to a value. */
  glides: number[] = [];
  setTargetAtTime(value: number, _start: number, timeConstant: number) {
    this.value = value;
    this.glides.push(timeConstant);
  }
}
class FakeNode {
  connected: unknown[] = [];
  disconnected = false;
  connect(node: unknown) {
    this.connected.push(node);
    return node;
  }
  disconnect() {
    this.connected = [];
    this.disconnected = true;
  }
}
class FakeGainNode extends FakeNode {
  gain = new FakeParam();
  channelCount = 2;
  channelCountMode = "max";
}
class FakeSourceNode extends FakeNode {
  constructor(readonly stream: FakeMediaStream) {
    super();
  }
}
class FakeContext {
  static instances: FakeContext[] = [];
  state: AudioContextState = "running";
  currentTime = 0;
  gains: FakeGainNode[] = [];
  sources: FakeSourceNode[] = [];
  limiter = Object.assign(new FakeNode(), {
    threshold: new FakeParam(),
    knee: new FakeParam(),
    ratio: new FakeParam(),
    attack: new FakeParam(),
    release: new FakeParam(),
  });
  destination = Object.assign(new FakeNode(), { stream: { id: "boost" } });
  resume = vi.fn(async () => {
    this.state = "running";
  });
  suspend = vi.fn(async () => {
    this.state = "suspended";
  });
  close = vi.fn(async () => {
    this.state = "closed";
  });
  constructor() {
    FakeContext.instances.push(this);
  }
  createDynamicsCompressor() {
    return this.limiter;
  }
  createMediaStreamDestination() {
    return this.destination;
  }
  trims: FakeGainNode[] = [];
  createGain() {
    const gain = new FakeGainNode();
    // The first gain is the graph's makeup trim; later ones belong to elements.
    if (this.limiter.connected.length === 0 && this.trims.length === 0)
      this.trims.push(gain);
    else this.gains.push(gain);
    return gain;
  }
  createChannelSplitter() {
    return new FakeNode();
  }
  createChannelMerger() {
    return new FakeNode();
  }
  createMediaStreamSource(stream: FakeMediaStream) {
    const source = new FakeSourceNode(stream);
    this.sources.push(source);
    return source;
  }
}
class FakeMediaStream {
  constructor(private tracks: MediaStreamTrack[] = []) {}
  getTracks() {
    return [...this.tracks];
  }
  getAudioTracks() {
    return this.tracks.filter((track) => track.kind === "audio");
  }
  addTrack(track: MediaStreamTrack) {
    this.tracks.push(track);
  }
  removeTrack(track: MediaStreamTrack) {
    this.tracks = this.tracks.filter((item) => item !== track);
  }
}
class FakeAudio {
  autoplay = false;
  srcObject: unknown = null;
  play = vi.fn(async () => {});
  pause = vi.fn();
  setAttribute() {}
}

function track(id: string): MediaStreamTrack {
  return { id, kind: "audio", readyState: "live" } as MediaStreamTrack;
}
function element(tracks: MediaStreamTrack[]): HTMLAudioElement {
  const el = new FakeAudio();
  el.srcObject = new FakeMediaStream(tracks);
  return el as unknown as HTMLAudioElement;
}
function install() {
  FakeContext.instances = [];
  vi.stubGlobal("AudioContext", FakeContext);
  vi.stubGlobal("MediaStream", FakeMediaStream);
  vi.stubGlobal("Audio", FakeAudio);
}

describe("panGains", () => {
  it("leaves the centre as it is and mirrors the sides", () => {
    expect(panGains(0).left).toBeCloseTo(1, 10);
    expect(panGains(0).right).toBeCloseTo(1, 10);
    for (const pan of [0.1, 0.3, 0.6]) {
      expect(panGains(pan).right).toBe(1);
      expect(panGains(-pan).left).toBe(1);
      expect(panGains(-pan).right).toBeCloseTo(panGains(pan).left, 10);
    }
  });

  it("keeps a third of a voice on the far side at the stage's edge", () => {
    expect(panGains(0.6).left).toBeCloseTo(0.325, 3);
    expect(panGains(-0.6).right).toBeCloseTo(0.325, 3);
  });
});

describe("playback boost", () => {
  afterEach(() => {
    resetPlaybackBoostForTests();
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });

  it("routes every track of an element through one gain into the limiter", () => {
    install();
    const a = track("a"),
      b = track("b");
    const el = element([a, b]);
    expect(boost(el, 1.5)).toBe(true);
    const ctx = FakeContext.instances[0]!;
    expect(ctx.gains).toHaveLength(1);
    expect(ctx.gains[0]!.gain.value).toBe(1.5);
    expect(ctx.gains[0]!.connected).toEqual([ctx.limiter]);
    expect(ctx.limiter.connected).toEqual([ctx.trims[0]]);
    expect(ctx.trims[0]!.connected).toEqual([ctx.destination]);
    // The trim cancels the compressor's makeup gain (0.6 × 5.7 dB here).
    const { threshold, ratio } = ctx.limiter;
    const lossDb = threshold.value * (1 - 1 / ratio.value);
    expect(20 * Math.log10(ctx.trims[0]!.gain.value)).toBeCloseTo(
      0.6 * lossDb,
      6,
    );
    expect(threshold.value).toBe(-6);
    expect(ctx.sources.map((source) => source.stream.getTracks())).toEqual([
      [a],
      [b],
    ]);
    expect(boostOutput()?.srcObject).toBe(ctx.destination.stream);

    // Later track changes follow the element's stream.
    const stream = el.srcObject as unknown as FakeMediaStream;
    stream.removeTrack(a);
    const c = track("c");
    stream.addTrack(c);
    expect(boost(el, 2)).toBe(true);
    expect(ctx.gains).toHaveLength(1);
    expect(ctx.gains[0]!.gain.value).toBe(2);
    expect(ctx.sources[0]!.disconnected).toBe(true);
    expect(ctx.sources[2]!.stream.getTracks()).toEqual([c]);
  });

  it("shares one context and idles it with the last boost", async () => {
    install();
    const first = element([track("a")]),
      second = element([track("b")]);
    boost(first, 1.2);
    boost(second, 1.8);
    expect(FakeContext.instances).toHaveLength(1);
    const ctx = FakeContext.instances[0]!;
    expect(ctx.gains.map((gain) => gain.gain.value)).toEqual([1.2, 1.8]);
    expect(releaseBoost(first)).toBe(true);
    expect(ctx.close).not.toHaveBeenCalled();
    expect(isBoosted(first)).toBe(false);
    const out = boostOutput() as unknown as FakeAudio;
    expect(releaseBoost(second)).toBe(true);
    expect(ctx.suspend).toHaveBeenCalled();
    expect(out.pause).toHaveBeenCalled();
    expect(ctx.close).not.toHaveBeenCalled();
    expect(releaseBoost(second)).toBe(false);

    // Crossing 100 % again reuses the same context and output.
    boost(first, 1.5);
    expect(FakeContext.instances).toHaveLength(1);
    expect(boostOutput()).toBe(out as unknown as HTMLAudioElement);
    await startBoostOutput();
    expect(ctx.resume).toHaveBeenCalled();
    expect(out.play).toHaveBeenCalled();
  });

  it("stays on the element where Web Audio or a stream is missing", () => {
    expect(boost(element([track("a")]), 1.5)).toBe(false);
    install();
    const empty = new FakeAudio() as unknown as HTMLAudioElement;
    expect(boost(empty, 1.5)).toBe(false);
    expect(FakeContext.instances).toHaveLength(0);
  });

  it("reports blocked output while the context cannot resume", async () => {
    install();
    vi.useFakeTimers();
    const el = element([track("a")]);
    boost(el, 1.5);
    const ctx = FakeContext.instances[0]!;
    ctx.state = "suspended";
    ctx.resume.mockImplementation(() => new Promise(() => {}));
    const started = startBoostOutput();
    const outcome = expect(started).rejects.toMatchObject({
      name: "NotAllowedError",
    });
    await vi.advanceTimersByTimeAsync(1000);
    await outcome;
    ctx.resume.mockImplementation(async () => {
      ctx.state = "running";
    });
    await startBoostOutput();
    expect((boostOutput() as unknown as FakeAudio).play).toHaveBeenCalled();
  });

  it("starts a voice at its place and glides it to the next within 200 ms", () => {
    install();
    const el = element([track("a")]);
    expect(boost(el, 0.8, -0.6)).toBe(true);
    const ctx = FakeContext.instances[0]!;
    const [volume, left, right] = ctx.gains as [
      FakeGainNode,
      FakeGainNode,
      FakeGainNode,
    ];
    expect(volume.gain.value).toBe(0.8);
    // Both sides also for a mono voice.
    expect(volume.channelCount).toBe(2);
    expect(volume.channelCountMode).toBe("explicit");
    expect(left.gain.value).toBe(1);
    expect(right.gain.value).toBeCloseTo(0.325, 3);
    expect([...left.gain.glides, ...right.gain.glides]).toEqual([]);

    boost(el, 0.8, 0.6);
    expect(ctx.gains).toHaveLength(3);
    expect(left.gain.value).toBeCloseTo(0.325, 3);
    expect(right.gain.value).toBe(1);
    // Three time constants are 95 % of the way.
    for (const side of [left, right])
      expect(side.gain.glides.map((constant) => constant * 3)).toEqual([
        expect.closeTo(0.2, 6),
      ]);
  });

  it("plays a boosted voice without its place once placing ends", () => {
    install();
    const el = element([track("a")]);
    boost(el, 1.5, 0.3);
    const ctx = FakeContext.instances[0]!;
    expect(ctx.gains[0]!.connected).not.toEqual([ctx.limiter]);
    boost(el, 1.5);
    expect(ctx.gains[0]!.connected).toEqual([ctx.limiter]);
    expect(ctx.gains[0]!.gain.value).toBe(1.5);
  });
});
