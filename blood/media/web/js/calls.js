// A call in a page. The page draws; everything else happens in worker.js.
//
//   const call = await Call.join({ join, onEvent });
//   await call.openSound({ microphone: {}, speaker: "" });
//   await call.shareCamera({ width: 1280, height: 720, fps: 30 });
//   call.show(seat, "Camera", "Large", canvas);
//   await call.leave();
//
// `join` is `model.Call.Join`. Without one there is no call, only the devices and the engine: for a test
// of the microphone, or a sound of the program. `onEvent(name, fields)` gets what media/web/bridge.blood calls
// `Act.Tell`, and Died, Way, Detour, Trouble, Blank, Dark, State and Closed from the worker.
import { Engine } from "./engine.js";
import { Sound } from "./sound.js";

let module;
const LOADS_WITHIN = 60_000;
// Whoever has no program for calls reads something else than somebody whose line broke.
const missing = (e) => Object.assign(e, { how: "Missing" });
const compiled = () => (module ??= fetch(new URL("./calls.wasm", import.meta.url), { signal: AbortSignal.timeout(LOADS_WITHIN) })
  .then((r) => { if (!r.ok) throw new Error(`calls.wasm: ${r.status}`); return r.arrayBuffer(); })
  .then(WebAssembly.compile).catch((e) => { module = null; throw missing(e instanceof DOMException ? new Error(e.message) : e); }));
/** Loads what a call needs before there is one. */
export const prepare = async () => void (await compiled());
const RETRY_SOUND = 2000;
const ENDS_WITHIN = 3000;

// Its own small instance, only to ask what to ask devices for: "microphone", "camera" or "screen".
let asker;
const asks = () => (asker ??= compiled().then((module) => Engine.load(module)));
export const constraints = async (kind, wish) => (await asks()).constraints(kind, wish);

export class Call {
  // `detour` skips WebTransport, `synthetic` brings its own voice and pictures and opens no device.
  static async join({ join, host = location.hostname, ws = `${location.protocol === "https:" ? "wss" : "ws"}://${location.host}/media`, onEvent = () => {}, detour, synthetic }) {
    const c = new Call();
    const wasm = await compiled();
    c.asks = await asks();
    c.onEvent = onEvent;
    c.sound = null;
    c.shared = {};
    c.runs = false;
    c.settings = null;
    c.voice = {};
    c.background = "Off";
    c.veil = null;
    c.waiting = [];
    c.closed = new Promise((r) => (c.finished = r));
    c.worker = new Worker(new URL("./worker.js", import.meta.url), { type: "module" });
    c.worker.onmessage = ({ data: [name, fields] }) => { c.runs = true; c.heard(name, fields); };
    c.worker.onerror = (e) => {
      if (c.runs) return onEvent("Trouble", { what: "worker", why: e.message });
      // It never began, so nothing else would ever say that this call does not come.
      onEvent("Trouble", { what: "worker", how: "Missing", why: e.message ?? "worker.js did not load" });
      onEvent("Ended", { why: "Lost" });
      c.end();
    };
    c.send("Start", { module: wasm, join, host, ws, detour, synthetic });
    c.unload = () => c.send("Close");
    addEventListener("pagehide", c.unload);
    return c;
  }

  send(name, fields = {}, move = []) { this.worker?.postMessage([name, fields], move); }
  wish(wish) { this.send("Wish", { wish }); }

  heard(name, fields) {
    if (name === "State") for (const answer of this.waiting.splice(0)) answer(fields);
    if (name === "Dark") this.dark(fields.source);
    if (name === "Ended" || name === "Died") this.closeSound();
    // The page may go on with the same screen in the next call.
    if (name === "Died") delete this.shared.Live;
    if (name === "Closed") this.end();
    this.onEvent(name, fields);
  }

  // `null` when the call is over.
  state() {
    if (!this.worker) return Promise.resolve(null);
    return new Promise((answer) => { this.waiting.push(answer); this.send("State"); });
  }

  // After NeedsTicket: `join` is a new `model.Call.Join` for the same channel.
  renew(join) { this.send("Renew", { join }); }

  // ---- sound ----

  // Opens microphone and loudspeaker, or other ones. `microphone: null` only listens.
  async openSound(settings = {}) {
    clearTimeout(this.retry);
    this.settings = settings;
    await this.closeSound();
    const { microphone = {}, speaker = "" } = settings;
    const wanted = { device: "", ...this.processing(), ...microphone };
    const constraints = microphone && this.asks.constraints("microphone", wanted);
    const sound = (this.sound = new Sound((name, port) => this.send(name, { port }, [port]), (why) => this.lost(why)));
    try {
      const { heard } = await sound.open({ constraints, speaker });
      if (heard) this.onEvent("Trouble", { what: "microphone", ...heard });
      else if (microphone) this.onEvent("Works", { what: "microphone" });
      this.onEvent("Works", { what: "sound" });
      sound.onBlocked = (blocked) => this.onEvent("Blocked", { blocked });
      if (this.shared.Live && this.sound === sound) sound.live(this.shared.Live);
      this.delays = setInterval(() => this.wish({ SpeakerDelay: { us: sound.delay() } }), 1000);
    } catch (e) {
      if (this.sound === sound) this.lost(e.message);
    }
  }

  // What the browser itself does with the microphone.
  processing({ echo = true, filter = "Standard", system_filter = true } = this.voice) {
    return { echo_cancellation: echo, noise_suppression: filter === "System" && system_filter, stereo: filter === "Original" };
  }

  // The device that was chosen may be gone, so the one the system prefers comes next.
  lost(why) {
    this.onEvent("Trouble", { what: "sound", why });
    if (!this.settings || !this.worker) return;
    const { microphone } = this.settings;
    const next = { microphone: microphone === null ? null : { ...microphone, device: "" }, speaker: "" };
    clearTimeout(this.retry);
    this.retry = setTimeout(() => { if (this.worker) this.openSound(next); }, RETRY_SOUND);
  }

  async closeSound() {
    clearInterval(this.delays);
    const sound = this.sound;
    this.sound = null;
    await sound?.close();
  }

  // ---- pictures ----

  // With a background other than "Off" (model.Picture.Background) nothing of the room leaves the page.
  // An effect that cannot go on ends the camera, and says why as Trouble of the part "background".
  async shareCamera({ device = "", width = 1280, height = 720, fps = 30, background = this.background } = {}) {
    this.background = background;
    const stream = await navigator.mediaDevices.getUserMedia(this.asks.constraints("camera", { device, width, height, fps }));
    this.share("Camera", stream, fps, background);
  }

  // Another background, also while the camera is on.
  behind(background) {
    const old = this.background;
    this.background = background;
    const stream = this.shared.Camera;
    if (!stream || old === background) return;
    if (this.veil && background !== "Off") return this.veil.postMessage(["Choose", { effect: background }]);
    const fresh = new MediaStream(stream.getTracks().map((t) => t.clone()));
    this.share("Camera", fresh, this.fps, background);
  }

  // A thread that puts something else behind the person. Its pictures leave through `port`, and into
  // every canvas sent to it as "Canvas".
  static hider(effect, over, port) {
    const veil = new Worker(new URL("./veil-worker.js", import.meta.url), { type: "module" });
    veil.onmessage = ({ data: [, { why }] }) => over(why);
    veil.onerror = () => over("Broken");
    compiled().then((module) => veil.postMessage(["Start", { module, effect, port }], port ? [port] : []));
    return veil;
  }

  // The same for a camera that is in no call yet.
  static veiled(stream, effect, over) {
    const veil = Call.hider(effect, over);
    Call.feed(stream.getVideoTracks()[0], (name, fields, move) => veil.postMessage([name, fields], move), () => true);
    return veil;
  }

  // Where the pictures of a camera with an effect go.
  hide(effect) {
    const { port1, port2 } = new MessageChannel();
    const veil = (this.veil = Call.hider(effect, (why) => {
      if (this.veil !== veil) return;
      this.stopSharing("Camera");
      this.onEvent("Trouble", { what: "background", why });
    }, port1));
    this.send("Pictures", { source: "Camera", port: port2 }, [port2]);
    return (name, fields, move) => veil.postMessage([name, fields], move);
  }

  async shareScreen({ width = 1920, height = 1080, fps = 30, sound = true } = {}) {
    const stream = await navigator.mediaDevices.getDisplayMedia(this.asks.constraints("screen", { width, height, fps, sound }));
    this.share("Live", stream, fps);
    this.sound?.live(stream);
  }

  share(source, stream, fps, background = "Off") {
    if (!this.worker) return void stream.getTracks().forEach((t) => t.stop());
    this.dark(source);
    this.shared[source] = stream;
    if (source === "Camera") this.fps = fps;
    const hidden = background !== "Off";
    // The effect draws no more than that.
    if (hidden) fps = Math.min(fps, 30);
    const to = hidden ? this.hide(background) : (...what) => this.send(...what);
    const track = stream.getVideoTracks()[0];
    // The person can also stop it in the browser's own bar.
    track.onended = () => this.stopSharing(source);
    if (!Call.feed(track, to, () => this.worker, source) && !hidden) this.send("Pictures", { source });
    this.offer(source, stream, fps);
  }

  // Says how large and fast the pictures of `stream` are, also when they have changed.
  offer(source, stream, fps) {
    const { width, height } = stream.getVideoTracks()[0].getSettings();
    this.wish({ Share: { source, width, height, fps, sound: source === "Live" && stream.getAudioTracks().some((t) => t.enabled) } });
  }

  // Gives the pictures of `track` to a thread. False: they come one by one, as `read` says.
  static feed(track, to, goes, source) {
    if ("MediaStreamTrackProcessor" in window) {
      const { readable } = new MediaStreamTrackProcessor({ track });
      to("Pictures", { source, stream: readable }, [readable]);
      return true;
    }
    try {
      const copy = track.clone();
      to("Pictures", { source, track: copy }, [copy]);
      return true;
    } catch {
      Call.read(source, track, to, goes);
      return false;
    }
  }

  // Firefox has no MediaStreamTrackProcessor: a video element shows the track, and each picture is copied.
  static async read(source, track, to, goes) {
    const video = Object.assign(document.createElement("video"), { muted: true, playsInline: true, srcObject: new MediaStream([track]) });
    await video.play();
    const next = () => {
      if (track.readyState !== "live" || !goes()) return void (video.srcObject = null);
      const frame = new VideoFrame(video);
      to("Frame", { source, frame }, [frame]);
      video.requestVideoFrameCallback(next);
    };
    video.requestVideoFrameCallback(next);
  }

  // Pictures out of numbers instead of a device; only for a call with `synthetic`.
  pretend(source, { width, height, fps }) {
    this.send("Pictures", { source });
    this.wish({ Share: { source, width, height, fps, sound: false } });
  }

  stopSharing(source) {
    this.wish({ Share: { source, width: 0, height: 0, fps: 0, sound: false } });
    this.dark(source);
  }

  dark(source) {
    for (const t of this.shared[source]?.getTracks() ?? []) { t.onended = null; t.stop(); }
    delete this.shared[source];
    if (source === "Camera") { this.veil?.terminate(); this.veil = null; }
  }

  // Shows a picture of somebody in `canvas`, in the size "Small" or "Large"; "Off" ends it. A canvas
  // belongs to one tile for good.
  show(seat, source, size, canvas) {
    this.wish({ Show: { seat, source, size } });
    if (canvas) { const c = canvas.transferControlToOffscreen(); this.send("Canvas", { seat, source, canvas: c }, [c]); }
  }

  // What the Live of `seat` gives up first on a weak line: "AsSent", "Sharp" or "Smooth".
  prefer(seat, keep) { this.wish({ Prefer: { seat, keep } }); }

  // ---- the rest ----

  set({ muted, deafened }) { this.wish({ Set: { muted, deafened } }); }
  volume(user, gain) { this.wish({ Volume: { user, gain } }); }
  liveVolume(user, gain) { this.wish({ LiveVolume: { user, gain } }); }
  // `settings` is model.Voice.Settings; what is missing keeps its default.
  tune(settings) {
    const old = JSON.stringify(this.processing());
    this.voice = settings;
    this.wish({ Tune: { settings } });
    if (this.sound && JSON.stringify(this.processing()) !== old) this.openSound(this.settings);
  }
  // `settings` is model.Picture.Settings.
  look(settings) { this.wish({ Look: { settings } }); this.behind(settings.background ?? "Off"); }
  talk(down) { this.wish({ Talk: { down } }); }
  place(places) { this.wish({ Place: { places } }); }
  retryFilter() { this.wish("RetryFilter"); }
  chime(cue, percent) { this.wish({ Chime: { cue, percent } }); }
  gauge(on) { this.wish({ Gauge: { on } }); }
  record(on) { this.wish({ Record: { on } }); }
  replay(clean) { this.wish({ Replay: { clean } }); }
  forgetTape() { this.wish("ForgetTape"); }
  // Browsers start no sound before somebody pressed something on the page.
  startSound() { return this.sound?.start(); }

  async leave() {
    await this.closeSound();
    this.send("Close");
    // A thread that hangs never answers.
    const late = setTimeout(() => this.end(), ENDS_WITHIN);
    await this.closed;
    clearTimeout(late);
  }

  // Ends the thread at once and tells nobody. The Live stays with the page, which goes on with it in the next call.
  drop() {
    this.onEvent = () => {};
    delete this.shared.Live;
    this.end();
  }

  end() {
    removeEventListener("pagehide", this.unload);
    clearTimeout(this.retry);
    this.closeSound();
    this.dark("Camera");
    this.dark("Live");
    this.worker?.terminate();
    this.worker = null;
    for (const answer of this.waiting.splice(0)) answer(null);
    this.finished();
  }
}
