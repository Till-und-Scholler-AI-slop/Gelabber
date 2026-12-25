// The engine of a call in WebAssembly (media/wasm). Every method answers what there is to do:
// [name, fields, bytes] for each `Act` of media/web/bridge.blood.
const LANES = ["Main", "Sound"];
export const SLOTS = ["Voice", "Camera", "CameraSmall", "Live", "LiveSmall", "LiveSound"];
export const CODECS = ["H264", "Vp8", "Vp9", "Av1", "Hevc"];
const SOURCES = ["Camera", "Live"];
export const MODELS = ["Standard", "Strong"];
export const BLOCK = 480;

// Microseconds since 1970 that never step back, so that all threads of a page share one clock.
export const now = () => (performance.timeOrigin + performance.now()) * 1000;

const text = new TextDecoder();
const utf8 = new TextEncoder();

export class Engine {
  // `broke` hears it when the engine breaks. It has lost its call then, and would answer nothing for ever.
  static async load(module, broke = () => {}) {
    const { exports } = await WebAssembly.instantiate(module, {});
    exports.__wasm_call_ctors?.();
    const heard = (f) => (...a) => { try { return f(...a); } catch (e) { broke(e); throw e; } };
    return new Engine(Object.fromEntries(Object.entries(exports).map(([name, x]) => [name, typeof x === "function" ? heard(x) : x])));
  }

  constructor(wasm) {
    this.wasm = wasm;
    this.call = 0n;
    this.scratch = 0;
    this.room = 0;
  }

  // Scratch memory for `size` bytes. It moves when it grows, so nobody keeps the address.
  at(size) {
    if (size > this.room) {
      if (this.scratch) this.wasm.blood_free(this.scratch, this.room);
      this.room = Math.max(size, 65536, this.room * 2);
      this.scratch = this.wasm.blood_alloc(this.room, 16) >>> 0;
      if (!this.scratch) throw new Error("the call engine has no memory left");
    }
    return this.scratch;
  }

  bytes(data) {
    const p = this.at(data.length);
    new Uint8Array(this.wasm.memory.buffer, p, data.length).set(data);
    return p;
  }

  samples(pcm) {
    const p = this.at(pcm.length * 4);
    new Float32Array(this.wasm.memory.buffer, p, pcm.length).set(pcm);
    return p;
  }

  acts(length) {
    if (!length) return [];
    const p = this.at(length);
    this.wasm.call_records(this.call, p, length);
    const all = new Uint8Array(this.wasm.memory.buffer, p, length).slice();
    const view = new DataView(all.buffer);
    const acts = [];
    for (let i = 0; i < length; ) {
      const json = view.getUint32(i, true), data = view.getUint32(i + 4, true);
      const act = JSON.parse(text.decode(all.subarray(i + 8, i + 8 + json)));
      // One without fields is only its name.
      const [name, fields] = typeof act === "string" ? [act, {}] : Object.entries(act)[0];
      acts.push([name, fields, all.subarray(i + 8 + json, i + 8 + json + data)]);
      i += 8 + json + data;
    }
    return acts;
  }

  open(ticket) {
    const t = utf8.encode(ticket);
    this.call = this.wasm.call_open(this.bytes(t), t.length, now());
    if (!this.call) throw new Error("the call engine did not start");
    return this.acts(this.wasm.call_on_time(this.call, now()));
  }

  // Without a call: a test of the microphone, or a sound of the program.
  alone() {
    this.call = this.wasm.call_alone(now());
    if (!this.call) throw new Error("the call engine did not start");
    return this.acts(this.wasm.call_on_time(this.call, now()));
  }

  close() { if (this.call) this.wasm.call_close(this.call); this.call = 0n; }
  up(lane) { return this.acts(this.wasm.call_up(this.call, LANES.indexOf(lane), now())); }
  down(lane) { return this.acts(this.wasm.call_down(this.call, LANES.indexOf(lane), now())); }
  receive(lane, object) { return this.acts(this.wasm.call_receive(this.call, LANES.indexOf(lane), this.bytes(object), object.length, now())); }
  microphone(pcm) {
    const began = performance.now();
    const length = this.wasm.call_microphone(this.call, this.samples(pcm), pcm.length, now(), this.took ?? 0);
    this.took = (performance.now() - began) * 1000;
    return this.acts(length);
  }
  liveSound(pcm) { return this.acts(this.wasm.call_live_sound(this.call, this.samples(pcm), pcm.length, now())); }
  wantsPicture(slot) { return this.wasm.call_wants_picture(this.call, SLOTS.indexOf(slot), now()) !== 0; }
  picture(slot, codec, key, spare, taken, data) {
    return this.acts(this.wasm.call_picture(this.call, SLOTS.indexOf(slot), CODECS.indexOf(codec), key ? 1 : 0, spare ? 1 : 0, taken, this.bytes(data), data.length, now()));
  }
  broke(seat, source) { return this.acts(this.wasm.call_broke(this.call, seat, SOURCES.indexOf(source), now())); }
  onTime() { return this.acts(this.wasm.call_on_time(this.call, now())); }
  loaded(model, data) { return this.acts(this.wasm.call_loaded(this.call, MODELS.indexOf(model), this.bytes(data), data.length, now())); }

  wish(wish) {
    const t = utf8.encode(JSON.stringify(wish));
    return this.acts(this.wasm.call_wish(this.call, this.bytes(t), t.length, now()));
  }

  // The next 10 ms for the loudspeaker, left and right in turn.
  play() {
    const p = this.at(BLOCK * 8);
    this.wasm.call_play(this.call, p, BLOCK * 2, now());
    return new Float32Array(this.wasm.memory.buffer, p, BLOCK * 2).slice();
  }

  state() {
    for (let room = 16384; ; ) {
      const p = this.at(room);
      const length = this.wasm.call_state(this.call, p, room);
      if (length <= room) return JSON.parse(text.decode(new Uint8Array(this.wasm.memory.buffer, p, length)) || "null");
      room = length;
    }
  }

  // What to ask a device for; see media/web/capture.blood. kind: "microphone", "camera", "screen".
  constraints(kind, wish) {
    const t = utf8.encode(JSON.stringify(wish));
    const p = this.at(t.length + 2048);
    new Uint8Array(this.wasm.memory.buffer, p, t.length).set(t);
    const length = this.wasm.call_constraints(["microphone", "camera", "screen"].indexOf(kind), p, t.length, p + t.length, 2048);
    if (!length) throw new Error(`no ${kind} can be asked for like that`);
    return JSON.parse(text.decode(new Uint8Array(this.wasm.memory.buffer, p + t.length, length)));
  }
}
