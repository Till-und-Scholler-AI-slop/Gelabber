// Voice and pictures out of numbers, for tests and for looking at a call on a machine whose sound
// nobody may touch. It opens no device: samples follow the clock, and what would be played is only
// examined.
import { now, BLOCK } from "./engine.js";

const RATE = 48000;
// The number of a picture is a row of black and white fields, which survive any codec. No canvas,
// because browsers may wait for the graphics or sound of the machine before they give one out.
const FIELDS = 16, ROWS = 8;
const color = (r, g, b) => (255 << 24) | (b << 16) | (g << 8) | r;

class Drawing {
  constructor(width, height) {
    Object.assign(this, { width, height, bytes: new Uint8Array(width * height * 4) });
    this.points = new Uint32Array(this.bytes.buffer);
  }

  box(x, y, w, h, c) {
    const from = Math.max(0, x | 0), to = Math.min(this.width, (x + w) | 0), end = Math.min(this.height, (y + h) | 0);
    for (let row = y | 0; row < end; row++) this.points.fill(c, row * this.width + from, row * this.width + to);
  }

  frame(step, timestamp) {
    const { width, height } = this, w = width / FIELDS, h = height / ROWS;
    this.points.fill(color(40 + (step % 120), 90, 130));
    for (let i = 0; i < 12; i++) this.box(((step * 9 + i * 150) % (width + 100)) - 100, h * 2 + ((i * 53) % (height - h * 3)), 90, 60, color((i * 37 + step * 11) % 256, 200, (i * 91) % 256));
    for (let i = 0; i < FIELDS; i++) this.box(i * w, 0, w + 1, h, (step >> i) & 1 ? color(255, 255, 255) : color(0, 0, 0));
    return new VideoFrame(this.bytes, { format: "RGBX", codedWidth: width, codedHeight: height, timestamp });
  }
}

async function readStep(frame) {
  const bytes = new Uint8Array(frame.allocationSize());
  const [{ offset, stride }] = await frame.copyTo(bytes);
  // Brightness first in the formats of video, green second in the others.
  const { format, displayWidth, displayHeight } = frame;
  const [size, part] = format.startsWith("I4") || format === "NV12" ? [1, 0] : [4, 1];
  const row = offset + stride * Math.floor(displayHeight / ROWS / 2);
  let step = 0;
  for (let i = 0; i < FIELDS; i++) if (bytes[row + Math.floor(((i + 0.5) * displayWidth) / FIELDS) * size + part] > 128) step |= 1 << i;
  return step;
}

// How strong `hz` is in `pcm`, one channel of two.
function strength(pcm, hz) {
  const k = 2 * Math.cos((2 * Math.PI * hz) / RATE);
  let a = 0, b = 0;
  for (let i = 0; i < pcm.length; i += 2) { const c = pcm[i] + k * a - b; b = a; a = c; }
  return (2 * Math.sqrt(Math.max(0, a * a + b * b - k * a * b))) / (pcm.length / 2);
}

// `voice` is a tone in Hz or 0, `hears` the tones to look for, `camera` and `live` are
// { width, height, fps } or absent.
export function pretend({ voice = 0, hears = [], camera, live }, { engine, obey, pictures }) {
  const start = now();
  let sample = 0, played = 0;
  const tones = Object.fromEntries(hears.map((hz) => [hz, []]));
  const shown = new Map();
  let window = [], reading = Promise.resolve();
  const drawn = Object.entries({ Camera: camera, Live: live }).filter(([, c]) => c).map(([source, c]) => ({ source, fps: c.fps, drawing: new Drawing(c.width, c.height), step: 0 }));

  return {
    turn() {
      const due = ((now() - start) * RATE) / 1e6;
      while (sample + BLOCK <= due) {
        const pcm = new Float32Array(BLOCK);
        if (voice) for (let i = 0; i < BLOCK; i++) pcm[i] = 0.3 * Math.sin((2 * Math.PI * voice * (sample + i)) / RATE);
        sample += BLOCK;
        obey(engine.microphone(pcm));
      }
      while (played + BLOCK <= due) {
        // A loudspeaker plays nothing while this thread stands still, and asks for no more after it.
        const missed = due - played > 4 * BLOCK;
        played += BLOCK;
        window.push(...(missed ? new Float32Array(2 * BLOCK) : engine.play()));
        if (window.length < BLOCK * 20) continue;
        for (const hz of hears) tones[hz].push(strength(window, hz));
        window = [];
      }
      for (const d of drawn) {
        if ((now() - start) * d.fps < d.step * 1e6) continue;
        d.step++;
        pictures(d.source, d.drawing.frame(d.step, Math.round(now() - start)));
      }
    },
    saw(seat, source, frame, taken, at) {
      const key = `${seat} ${source}`;
      if (!shown.has(key)) shown.set(key, { seat, source, steps: [], ways: [], width: 0, height: 0 });
      const s = shown.get(key);
      const copy = frame.clone();
      reading = reading.then(() => readStep(copy)).then((step) => s.steps.push(step)).finally(() => copy.close());
      s.ways.push(at - taken);
      s.width = frame.displayWidth;
      s.height = frame.displayHeight;
    },
    // What was heard in each 100 ms, and what was seen, since the last time.
    seen() {
      return { tones: Object.fromEntries(hears.map((hz) => [hz, tones[hz].splice(0)])), pictures: [...shown.values()].map((s) => ({ ...s, steps: s.steps.splice(0), ways: s.ways.splice(0) })) };
    },
  };
}
