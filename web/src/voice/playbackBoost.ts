// Playback above 100 %, and voices with a place between left and right
// (GEL-194). An audio element can do neither, so a boosted element keeps
// playing its stream, muted (Chromium feeds remote WebRTC audio to Web Audio
// only while an element plays it), and its tracks run through one shared graph
// instead:
//   track sources -> gain per element (-> place) -> limiter -> output element.
// The output element keeps output-device selection and autoplay handling on
// the element path the session already uses.

/** Peaks above this are compressed 20:1, so a boost cannot clip. */
const LIMIT_THRESHOLD_DB = -6;
const LIMIT_RATIO = 20;
/** A compressor adds makeup gain of 0.6 × its loss at full scale (Web Audio
 * spec, as Chromium and Firefox implement it). This trim takes it back, so
 * speech below the threshold keeps exactly the slider's gain. */
const MAKEUP_TRIM =
  10 ** ((0.6 * LIMIT_THRESHOLD_DB * (1 - 1 / LIMIT_RATIO)) / 20);

/** A voice is 95 % of the way to a new place after 200 ms. */
const PAN_TIME_CONSTANT = 0.2 / 3;

type Place = {
  input: ChannelSplitterNode;
  left: GainNode;
  right: GainNode;
  output: ChannelMergerNode;
};
type Boost = {
  gain: GainNode;
  place: Place | null;
  sources: Map<MediaStreamTrack, MediaStreamAudioSourceNode>;
};
type Graph = {
  ctx: AudioContext;
  limiter: DynamicsCompressorNode;
  out: HTMLAudioElement;
};

const boosts = new Map<HTMLAudioElement, Boost>();
let graph: Graph | null = null;

function ensureGraph(): Graph | null {
  if (graph) return graph;
  if (
    typeof AudioContext === "undefined" ||
    typeof MediaStream === "undefined" ||
    typeof Audio === "undefined"
  )
    return null;
  let ctx: AudioContext | undefined;
  try {
    ctx = new AudioContext({ latencyHint: "interactive" });
    // Peaks the gain pushes towards full scale end below it instead of
    // clipping; quieter speech passes at the slider's gain.
    const limiter = ctx.createDynamicsCompressor();
    limiter.threshold.value = LIMIT_THRESHOLD_DB;
    limiter.knee.value = 0;
    limiter.ratio.value = LIMIT_RATIO;
    limiter.attack.value = 0.003;
    limiter.release.value = 0.1;
    const trim = ctx.createGain();
    trim.gain.value = MAKEUP_TRIM;
    const destination = ctx.createMediaStreamDestination();
    limiter.connect(trim);
    trim.connect(destination);
    const out = new Audio();
    out.autoplay = true;
    out.setAttribute("playsinline", "true");
    out.srcObject = destination.stream;
    graph = { ctx, limiter, out };
    return graph;
  } catch {
    void ctx?.close().catch(() => {});
    return null;
  }
}

/** Without boosts the graph idles: a later boost (the slider crossing
 * 100 %, a reconnect) resumes it instead of needing a new context. */
function idleGraph(): void {
  const shared = graph;
  if (!shared) return;
  shared.out.pause?.();
  void shared.ctx.suspend().catch(() => {});
}

function closeGraph(): void {
  const shared = graph;
  graph = null;
  if (!shared) return;
  shared.out.pause?.();
  shared.out.srcObject = null;
  void shared.ctx.close().catch(() => {});
}

/** What each side plays of a voice at `pan` (-1 left, 1 right): equal power,
 * with the nearer side at 1, so that no place is louder than the centre and
 * the sides can never clip. The desktop app's `PanGains` (voice_pan.h). */
export function panGains(pan: number): { left: number; right: number } {
  const angle = ((pan + 1) * Math.PI) / 4;
  const left = Math.cos(angle);
  const right = Math.sin(angle);
  const nearer = Math.max(left, right);
  return { left: left / nearer, right: right / nearer };
}

/** Puts `entry` at `pan`: at once where it was not placed before, else
 * gliding there. Null takes it out of the placement again. */
function place(entry: Boost, shared: Graph, pan: number | null): void {
  if (pan === null) {
    if (!entry.place) return;
    entry.gain.disconnect();
    entry.place.output.disconnect();
    entry.place = null;
    entry.gain.connect(shared.limiter);
    return;
  }
  const { left, right } = panGains(pan);
  const placed = entry.place;
  if (placed) {
    const now = shared.ctx.currentTime;
    placed.left.gain.setTargetAtTime(left, now, PAN_TIME_CONSTANT);
    placed.right.gain.setTargetAtTime(right, now, PAN_TIME_CONSTANT);
    return;
  }
  const { ctx } = shared;
  const next: Place = {
    input: ctx.createChannelSplitter(2),
    left: ctx.createGain(),
    right: ctx.createGain(),
    output: ctx.createChannelMerger(2),
  };
  next.left.gain.value = left;
  next.right.gain.value = right;
  next.input.connect(next.left, 0);
  next.input.connect(next.right, 1);
  next.left.connect(next.output, 0, 0);
  next.right.connect(next.output, 0, 1);
  next.output.connect(shared.limiter);
  entry.gain.disconnect();
  // Two channels also for a mono voice: the splitter leaves one out.
  entry.gain.channelCount = 2;
  entry.gain.channelCountMode = "explicit";
  entry.gain.connect(next.input);
  entry.place = next;
}

/**
 * Plays `el` at `gain` through the shared graph, with a `pan` from its
 * place, and follows its current audio tracks. False when this browser
 * cannot: the caller then stays on the element at up to 100 %.
 */
export function boost(
  el: HTMLAudioElement,
  gain: number,
  pan: number | null = null,
): boolean {
  const stream = el.srcObject as MediaStream | null;
  if (!stream || typeof stream.getAudioTracks !== "function") {
    releaseBoost(el);
    return false;
  }
  const shared = ensureGraph();
  if (!shared) return false;
  let entry = boosts.get(el);
  if (!entry) {
    const node = shared.ctx.createGain();
    // A placed voice can be below 100 %, which the glide up from 100 % would
    // start too loud.
    if (pan !== null) node.gain.value = gain;
    node.connect(shared.limiter);
    entry = { gain: node, place: null, sources: new Map() };
    boosts.set(el, entry);
  }
  place(entry, shared, pan);
  entry.gain.gain.setTargetAtTime(gain, shared.ctx.currentTime, 0.015);
  const tracks = stream
    .getAudioTracks()
    .filter((track) => track.readyState !== "ended");
  for (const [track, node] of entry.sources) {
    if (tracks.includes(track)) continue;
    node.disconnect();
    entry.sources.delete(track);
  }
  for (const track of tracks) {
    if (entry.sources.has(track)) continue;
    try {
      // One source per track: a stream source only reads its first track.
      const node = shared.ctx.createMediaStreamSource(new MediaStream([track]));
      node.connect(entry.gain);
      entry.sources.set(track, node);
    } catch {
      // Left out; the element still carries it once the boost is released.
    }
  }
  if (tracks.length > 0 && entry.sources.size === 0) {
    releaseBoost(el);
    return false;
  }
  return true;
}

/** Back to the element's own output. True if `el` was boosted. */
export function releaseBoost(el: HTMLAudioElement): boolean {
  const entry = boosts.get(el);
  if (!entry) return false;
  boosts.delete(el);
  for (const node of entry.sources.values()) node.disconnect();
  entry.gain.disconnect();
  entry.place?.output.disconnect();
  if (boosts.size === 0) idleGraph();
  return true;
}

export function isBoosted(el: HTMLAudioElement): boolean {
  return boosts.has(el);
}

/** The element that plays every boosted stream, for output-device changes. */
export function boostOutput(): HTMLAudioElement | null {
  return graph?.out ?? null;
}

/**
 * Starts the shared output. Rejects like `HTMLMediaElement.play()` while the
 * browser still blocks audio, so the caller can ask for a click.
 */
export async function startBoostOutput(): Promise<void> {
  const shared = graph;
  if (!shared) return;
  if (shared.ctx.state !== "running") {
    // resume() stays pending without user activation instead of failing.
    await Promise.race([
      shared.ctx.resume(),
      new Promise((resolve) => setTimeout(resolve, 1000)),
    ]);
    if (graph !== shared) return;
    // Re-read: TypeScript keeps the narrowing from before the await.
    if ((shared.ctx.state as AudioContextState) !== "running")
      throw new DOMException("audio output is blocked", "NotAllowedError");
  }
  await shared.out.play();
}

/** Tests: drop every boost and the shared graph. */
export function resetPlaybackBoostForTests(): void {
  for (const el of [...boosts.keys()]) releaseBoost(el);
  closeGraph();
}
