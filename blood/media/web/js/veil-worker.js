// The thread of a camera with an effect: pictures come in as a stream, as a track or one by one, and
// leave through a port once the room behind the person is replaced. What fails ends the effect; no
// picture ever passes as it came. The work is done by the package `veil`.
import { now } from "./engine.js";

const FORMATS = { I420: 0, NV12: 1, RGBA: 2, RGBX: 2, BGRA: 3, BGRX: 3 };
const WHY = ["", "Slow", "Late", "Broken"];
const pens = [];
let wasm, handle = 0n, out, base = 0, room = 0, wanted, over = false, busy = false;

const json = (x) => new TextEncoder().encode(JSON.stringify(x));

function memory(size) {
  if (size > room) {
    if (base) wasm.blood_free(base, room);
    room = size;
    base = wasm.blood_alloc(room, 16) >>> 0;
    if (!base) throw new Error("no memory");
  }
  return new Uint8Array(wasm.memory.buffer, base, size);
}

function end(why) {
  if (over) return;
  over = true;
  clearInterval(timer);
  postMessage(["Over", { why }]);
}

const look = () => { const why = wasm ? wasm.veil_over(handle, now()) : 0; if (why && handle) end(WHY[why]); };
let timer = 0;

// The bytes of a picture without gaps between the rows, in a format that `veil` knows.
async function read(frame) {
  const { x, y, width, height } = frame.visibleRect;
  const half = Math.ceil(width / 2), rows = Math.ceil(height / 2), size = width * height;
  if (frame.format in FORMATS && x % 2 === 0 && y % 2 === 0) {
    const layout = {
      I420: [{ offset: 0, stride: width }, { offset: size, stride: half }, { offset: size + half * rows, stride: half }],
      NV12: [{ offset: 0, stride: width }, { offset: size, stride: 2 * half }],
    }[frame.format] ?? [{ offset: 0, stride: 4 * width }];
    const bytes = memory(layout.length > 1 ? size + 2 * half * rows : 4 * size);
    await frame.copyTo(bytes, { layout, rect: { x, y, width, height } });
    return { width, height, size: bytes.length, format: frame.format, colorSpace: frame.colorSpace };
  }
  // Pictures that stay in the memory of the graphics card, and rare formats.
  const canvas = new OffscreenCanvas(width, height), pen = canvas.getContext("2d", { willReadFrequently: true });
  pen.drawImage(frame, 0, 0, width, height);
  const { data } = pen.getImageData(0, 0, width, height);
  memory(data.length).set(data);
  return { width, height, size: data.length, format: "RGBA" };
}

async function take(frame) {
  if (over || busy || !handle || !wasm.veil_takes(handle, now())) return frame.close();
  busy = true;
  try {
    const { width, height, size, format, colorSpace } = await read(frame);
    wasm.veil_draw(handle, FORMATS[format], width, height, base, size);
    if (wasm.veil_done(handle, now()) && !over) {
      const done = new VideoFrame(new Uint8Array(wasm.memory.buffer, base, size), { format, codedWidth: width, codedHeight: height, timestamp: frame.timestamp, colorSpace });
      for (const pen of pens) {
        const c = pen.canvas;
        if (c.width !== width || c.height !== height) { c.width = width; c.height = height; }
        pen.drawImage(done, 0, 0);
      }
      if (out) out.postMessage(done, [done]); else done.close();
    }
  } catch { wasm.veil_fails(handle); } finally { busy = false; frame.close(); }
  look();
}

const HEAR = {
  async Start({ module, effect, port }) {
    out = port;
    wanted = effect;
    timer = setInterval(look, 500);
    const answer = await fetch(new URL("./person.weights", import.meta.url));
    if (!answer.ok) throw new Error("no model");
    const file = new Uint8Array(await answer.arrayBuffer());
    const { exports } = await WebAssembly.instantiate(module, {});
    exports.__wasm_call_ctors?.();
    wasm = exports;
    const name = json(wanted);
    const all = memory(file.length + name.length);
    all.set(file);
    all.set(name, file.length);
    handle = wasm.veil_open(base, file.length, base + file.length, name.length, now());
    if (!handle) throw new Error("no effect");
  },
  Choose({ effect }) {
    wanted = effect;
    if (!handle || busy) return void (handle && setTimeout(HEAR.Choose, 5, { effect: wanted }));
    const name = json(effect);
    memory(name.length).set(name);
    wasm.veil_choose(handle, base, name.length);
  },
  async Pictures({ stream, track }) {
    const reader = (stream ?? new MediaStreamTrackProcessor({ track }).readable).getReader();
    for (;;) {
      const { value, done } = await reader.read();
      if (done || over) return value?.close();
      await take(value);
    }
  },
  Frame({ frame }) { return take(frame); },
  Canvas({ canvas }) { pens.push(canvas.getContext("2d", { alpha: false })); },
};

// The first picture has 20 seconds, whatever the reason that it does not come.
const began = now();
const late = setInterval(() => { if (handle || over) clearInterval(late); else if (now() - began > 20e6) { clearInterval(late); end("Late"); } }, 500);

onmessage = async ({ data: [name, fields] }) => { try { await HEAR[name](fields); } catch { end("Broken"); } };
