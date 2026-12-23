// Codes and shows pictures with WebCodecs.
import { now } from "./engine.js";

// `isConfigSupported` cannot be trusted: Firefox says yes to H.264 and fails, WebKit to VP8. So the
// next one is taken whenever one fails, for every encoder of this page.
const WAYS = [
  { name: "H264", codec: "avc1.42E02A", avc: { format: "annexb" }, hardwareAcceleration: "prefer-hardware" },
  { name: "H264", codec: "avc1.42E02A", avc: { format: "annexb" }, hardwareAcceleration: "no-preference" },
  { name: "Vp8", codec: "vp8", hardwareAcceleration: "no-preference" },
];
const DECODES = { H264: "avc1.42E02A", Vp8: "vp8", Vp9: "vp09.00.40.08", Av1: "av01.0.08M.08", Hevc: "hvc1.1.6.L123.B0" };
let way = 0;
// How often in a row a decoder of a codec failed without a single picture. Making one may block this
// thread, and with it the voices, so a codec that never works is given up.
const failures = {};
const FAILS_MOST = 2;

// Tests begin with a codec of their choice.
export function beginWith(name) { way = WAYS.findIndex((w) => w.name === name); }

// An encoder without an answer for this long is broken, although it does not say so.
const ANSWERS_WITHIN = 3_000_000;
// Pictures inside an encoder. More only add delay.
const INSIDE = 2;
// A screen on which nothing moves still sends a picture this often.
const REPEAT_AFTER = 900_000;

// One size of one source.
export class Coder {
  constructor(slot, onPicture, onTrouble) {
    Object.assign(this, { slot, onPicture, onTrouble, key: true, encoder: null, size: null, base: now(), asked: 0, answered: 0 });
  }

  code({ width, height, fps, bits }) {
    const same = this.size && this.size.width === width && this.size.height === height && this.size.fps === fps;
    this.size = { width, height, fps, bits };
    if (same && this.encoder?.state === "configured") this.encoder.configure(this.config());
    else this.start();
  }

  config() {
    const { name, ...rest } = WAYS[this.way];
    const { width, height, fps, bits } = this.size;
    return { ...rest, width, height, framerate: fps, bitrate: bits, latencyMode: "realtime", bitrateMode: "constant" };
  }

  start() {
    this.shut();
    this.key = true;
    this.asked = this.answered = 0;
    while (way < WAYS.length) {
      this.way = way;
      const mine = new VideoEncoder({
        output: (chunk) => {
          if (this.encoder !== mine) return;
          this.answered = now();
          const data = new Uint8Array(chunk.byteLength);
          chunk.copyTo(data);
          this.onPicture(this.slot, WAYS[this.way].name, chunk.type === "key", chunk.timestamp + this.base, data);
        },
        error: (e) => { if (this.encoder === mine) this.failed(e); },
      });
      this.encoder = mine;
      try { return mine.configure(this.config()); } catch (e) { this.next(e); }
    }
    this.encoder = null;
    this.onTrouble("no video encoder works");
  }

  next(e) {
    this.onTrouble(`${WAYS[this.way].codec} ${WAYS[this.way].hardwareAcceleration}: ${e.message}`);
    if (way === this.way) way++;
  }

  failed(e) { this.next(e); this.start(); }

  push(frame, taken) {
    const e = this.encoder;
    if (!e || e.state !== "configured") return;
    if (this.asked && !this.answered && now() - this.asked > ANSWERS_WITHIN) return this.failed(new Error("it does not answer"));
    if (e.encodeQueueSize > INSIDE) return;
    // The encoder makes it smaller itself when it has to.
    const picture = new VideoFrame(frame, { timestamp: Math.round(taken - this.base) });
    try {
      e.encode(picture, { keyFrame: this.key });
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
  constructor(onBroken, onTrouble, onShown) { Object.assign(this, { onBroken, onTrouble, onShown, screen: null, decoder: null, base: 0, due: new Map(), waiting: [] }); }

  set canvas(c) { this.screen = c.getContext("2d", { alpha: false }); }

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
          this.due.delete(frame.timestamp);
          this.waiting.push({ frame, show: due, taken: frame.timestamp + this.base });
        },
        error: (e) => { if (this.decoder === mine) this.failed(codec, e); },
      });
      this.decoder = mine;
      mine.configure({ codec: DECODES[codec], optimizeForLatency: true });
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
  }

  // Puts the newest picture on the screen whose moment has come.
  present(at) {
    let next = null;
    while (this.waiting.length && this.waiting[0].show <= at) { next?.frame.close(); next = this.waiting.shift(); }
    if (!next) return;
    const { frame, taken } = next, c = this.screen?.canvas;
    if (c) {
      if (c.width !== frame.displayWidth || c.height !== frame.displayHeight) { c.width = frame.displayWidth; c.height = frame.displayHeight; }
      this.screen.drawImage(frame, 0, 0);
    }
    this.onShown?.(frame, taken, at);
    frame.close();
  }

  shut() {
    const d = this.decoder;
    this.decoder = null;
    if (d && d.state !== "closed") d.close();
    for (const w of this.waiting) w.frame.close();
    this.waiting = [];
    this.due.clear();
  }
}
