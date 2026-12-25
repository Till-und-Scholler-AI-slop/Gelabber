// Codes and shows pictures with WebCodecs.
import { now } from "./engine.js";

// The profile and level a size needs, as browsers want to read it.
const large = ({ width, height, fps }) => width * height * fps > 1920 * 1088 * 60;
const NAMES = {
  H264: (c) => (large(c) ? "avc1.42E034" : "avc1.42E02A"),
  Vp8: () => "vp8",
  Vp9: (c) => (large(c) ? "vp09.00.52.08" : "vp09.00.41.08"),
  Av1: (c) => (large(c) ? "av01.0.13M.08" : "av01.0.09M.08"),
  Hevc: () => "hvc1.1.6.L153.B0",
};
const CODES = ["H264", "Vp8", "Vp9", "Av1"];
const config = ({ codec, hardware }, size) => ({
  codec: NAMES[codec](size), width: size.width, height: size.height, framerate: size.fps, bitrate: size.bits,
  latencyMode: "realtime", bitrateMode: "constant", hardwareAcceleration: hardware ? "prefer-hardware" : software[codec] ?? "no-preference",
  ...(codec === "H264" && { avc: { format: "annexb" } }),
  // Nothing builds on every second picture. A browser that does not know the mode codes them all alike.
  ...(size.spares && layers.has(`${codec} ${hardware}`) && { scalabilityMode: "L1T2" }),
});
const software = {};
const layers = new Set();

// Whether the largest Live plays without a hitch. Every browser with this codec shows it somehow, and a
// weak device then stutters for the whole call.
async function smooth(codec) {
  const video = { width: 3840, height: 2160, framerate: 30, bitrate: 20_000_000 };
  const contentType = `video/mp4; codecs="${NAMES[codec]({ ...video, fps: 30 })}"`;
  const says = await globalThis.navigator?.mediaCapabilities?.decodingInfo({ type: "file", video: { contentType, ...video } }).catch(() => null);
  return !!says?.supported && says.smooth;
}

// What this browser says it can do. It cannot be trusted: Firefox says yes to H.264 and fails,
// WebKit to VP8. So the engine hears of every failure and takes another way.
export async function gear() {
  const size = { width: 1280, height: 720, fps: 30, bits: 1_500_000 };
  const yes = (ask) => ask.then((a) => a.supported, () => false);
  const decodes = async (codec) => (codec !== "Av1" || (await smooth(codec))) && (await yes(VideoDecoder.isConfigSupported({ codec: NAMES[codec](size), optimizeForLatency: true })));
  const shows = !("VideoDecoder" in globalThis) ? [] : (await Promise.all(Object.keys(NAMES).map(async (codec) => (await decodes(codec)) && codec))).filter(Boolean);
  if (!("VideoEncoder" in globalThis)) return { shows, codes: [] };
  const can = (coder) => yes(VideoEncoder.isConfigSupported(config(coder, size)));
  const codes = await Promise.all(CODES.map(async (codec) => {
    const hardware = await can({ codec, hardware: true });
    software[codec] = "prefer-software";
    if (!(await can({ codec, hardware: false }))) software[codec] = "no-preference";
    for (const how of [true, false]) {
      const name = `${codec} ${how}`;
      layers.add(name);
      if (!(await yes(VideoEncoder.isConfigSupported(config({ codec, hardware: how }, { ...size, spares: true }))))) layers.delete(name);
    }
    return [hardware && { codec, hardware: true }, (await can({ codec, hardware: false })) && { codec, hardware: false }];
  }));
  return { shows, codes: codes.flat().filter(Boolean) };
}

// How often in a row a decoder of a codec failed without a single picture. Making one may block this
// thread, and with it the voices, so a codec that never works is given up.
const failures = {};
const FAILS_MOST = 2;

// An encoder without an answer for this long is broken, although it does not say so.
const ANSWERS_WITHIN = 3_000_000;
// Pictures inside an encoder: this many, and fewer when it takes so long for one that they would add more than WAITS
// of delay. `encodeQueueSize` does not tell, because Chrome leaves out those that it has begun.
const INSIDE = 3, WAITS = 150_000;
// An encoder may leave out a picture without a word. It holds none after so many times what one takes.
const FORGETS = 4, FORGETS_LEAST = 400_000;
// A screen on which nothing moves still sends a picture this often.
const REPEAT_AFTER = 900_000;

// One size of one source.
export class Coder {
  // `cannot(coder)` is called when this way to code does not work here.
  constructor(slot, onPicture, cannot, onTrouble) {
    Object.assign(this, { slot, onPicture, cannot, onTrouble, key: true, encoder: null, size: null, base: now(), asked: 0, answered: 0, inside: [], took: 0 });
  }

  code(size) {
    const old = this.size;
    const same = old && ["width", "height", "fps", "spares"].every((k) => old[k] === size[k]) && old.coder.codec === size.coder.codec && old.coder.hardware === size.coder.hardware;
    this.size = size;
    if (same && this.encoder?.state === "configured") this.encoder.configure(config(size.coder, size));
    else this.start();
  }

  start() {
    this.shut();
    this.key = true;
    this.asked = this.answered = this.took = 0;
    this.inside = [];
    const { coder } = this.size;
    const mine = (this.encoder = new VideoEncoder({
      output: (chunk, about) => {
        if (this.encoder !== mine) return;
        const at = now(), done = this.inside.filter((p) => p.timestamp <= chunk.timestamp);
        this.inside = this.inside.slice(done.length);
        // It works on one after the other, so the time since the last one is what this one took.
        if (done.length) this.took = (at - Math.max(done[0].at, this.answered)) / done.length;
        this.answered = at;
        const data = new Uint8Array(chunk.byteLength);
        chunk.copyTo(data);
        this.onPicture(this.slot, coder.codec, chunk.type === "key", about?.svc?.temporalLayerId > 0, chunk.timestamp + this.base, data);
      },
      error: (e) => { if (this.encoder === mine) this.failed(e); },
    }));
    try { mine.configure(config(coder, this.size)); } catch (e) { this.failed(e); }
  }

  failed(e) {
    const { coder } = this.size;
    this.shut();
    this.onTrouble(`${coder.codec} ${coder.hardware ? "in hardware" : "in software"}: ${e.message}`);
    this.cannot(coder);
  }

  push(frame, taken) {
    const e = this.encoder;
    if (!e || e.state !== "configured") return;
    if (this.asked && !this.answered && now() - this.asked > ANSWERS_WITHIN) return this.failed(new Error("it does not answer"));
    if (this.inside.length && now() - Math.max(this.inside.at(-1).at, this.answered) > Math.max(FORGETS * (this.took || FORGETS_LEAST), FORGETS_LEAST)) this.inside = [];
    if (this.inside.length >= Math.min(INSIDE, Math.max(1, Math.floor(WAITS / this.took)))) return;
    // The encoder makes it smaller itself when it has to.
    const picture = new VideoFrame(frame, { timestamp: Math.round(taken - this.base) });
    try {
      e.encode(picture, { keyFrame: this.key });
      this.inside.push({ timestamp: picture.timestamp, at: now() });
      this.key = false;
      this.asked ||= now();
    } catch (x) { this.failed(x); } finally { picture.close(); }
  }

  shut() {
    const e = this.encoder;
    this.encoder = null;
    if (e && e.state !== "closed") e.close();
  }
}

// A camera or screen: hands its pictures to the coders and repeats the last one when nothing moves.
export class Source {
  constructor() { this.last = null; this.at = 0; this.stop = () => {}; }
  take(frame, coders) {
    this.last?.close();
    this.last = frame;
    this.at = now();
    for (const c of coders) c.push(frame, this.at);
  }
  look(coders) {
    if (!this.last || now() - this.at < REPEAT_AFTER) return;
    this.at = now();
    for (const c of coders) c.push(this.last, this.at);
  }
  close() { this.stop(); this.last?.close(); this.last = null; }
}

// Where the pictures of somebody are shown.
export class Tile {
  constructor(onBroken, onNever, onTrouble, onFirst, onShown) { Object.assign(this, { onFirst, seen: false, onBroken, onNever, onTrouble, onShown, screen: null, decoder: null, base: 0, due: new Map(), waiting: [] }); }

  set canvas(c) { this.screen = c.getContext("2d", { alpha: false }); this.seen = false; }

  decode({ fresh, codec, key, taken_us, show_us }, data) {
    if (failures[codec] >= FAILS_MOST) return;
    if (fresh || !this.decoder) {
      this.shut();
      this.base = taken_us;
      const mine = new VideoDecoder({
        output: (frame) => {
          failures[codec] = 0;
          const due = this.due.get(frame.timestamp);
          if (this.decoder !== mine || due === undefined) return frame.close();
          // What came before it and is still missing never comes: a decoder may leave pictures out.
          for (const at of this.due.keys()) if (at <= frame.timestamp) this.due.delete(at);
          this.waiting.push({ frame, show: due, taken: frame.timestamp + this.base });
        },
        error: (e) => { if (this.decoder === mine) this.failed(codec, e); },
      });
      this.decoder = mine;
      mine.configure({ codec: NAMES[codec]({ width: 1280, height: 720, fps: 30 }), optimizeForLatency: true });
    }
    const timestamp = taken_us - this.base;
    if (show_us != null) this.due.set(timestamp, show_us);
    try { this.decoder.decode(new EncodedVideoChunk({ type: key ? "key" : "delta", timestamp, data })); } catch (e) { this.failed(codec, e); }
  }

  failed(codec, e) {
    this.shut();
    failures[codec] = (failures[codec] ?? 0) + 1;
    if (failures[codec] < FAILS_MOST) return this.onBroken();
    this.onTrouble(`${codec} cannot be shown here: ${e.message}`);
    this.onNever(codec);
  }

  // Puts the newest picture on the screen whose moment has come.
  present(at) {
    let next = null;
    while (this.waiting.length && this.waiting[0].show <= at) { next?.frame.close(); next = this.waiting.shift(); }
    if (!next) return;
    const { frame, taken } = next, c = this.screen?.canvas;
    this.size = { width: frame.displayWidth, height: frame.displayHeight };
    if (c) {
      if (c.width !== frame.displayWidth || c.height !== frame.displayHeight) { c.width = frame.displayWidth; c.height = frame.displayHeight; }
      this.screen.drawImage(frame, 0, 0);
      if (!this.seen) this.onFirst();
      this.seen = true;
    }
    this.onShown?.(frame, taken, at);
    frame.close();
  }

  shut() {
    const d = this.decoder;
    this.decoder = null;
    this.seen = false;
    this.size = null;
    if (d && d.state !== "closed") d.close();
    for (const w of this.waiting) w.frame.close();
    this.waiting = [];
    this.due.clear();
  }
}

// The engine knows how large a picture was meant to be. On a weak line some encoders make it smaller by themselves, and
// only whoever decodes it sees that. `sizeOf(seat, source)` answers what came last.
export const asSeen = (flows, sizeOf) => flows.map((f) => {
  const size = f.seat && f.width && sizeOf(f.seat, f.stream.replace("Small", ""));
  return size ? { ...f, ...size } : f;
});
