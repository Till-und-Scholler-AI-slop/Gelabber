// What the page asks devices for, and that it closes all of them, with devices made of a few lines
// in place of the browser's. The camera and the screen are drawn canvases.
//   node media/web/test/devices.mjs
// Only in Chromium: Firefox asks the sound service of the machine before it gives out the stream of a
// canvas. Its way to read a camera, through a video element, runs here in Chromium.
import { launch, openPage, startServer, until } from "./lib.mjs";

const PRETENDED = () => {
  window.asked = [];
  window.order = [];
  window.refuse = {};
  const drawn = (sound, name) => {
    const canvas = Object.assign(document.createElement("canvas"), { width: 1280, height: 720 });
    const g = canvas.getContext("2d");
    let n = 0;
    setInterval(() => { g.fillStyle = `hsl(${(n += 7) % 360} 60% 50%)`; g.fillRect(0, 0, 1280, 720); }, 33);
    const stream = canvas.captureStream(30);
    const [track] = stream.getVideoTracks();
    const stop = track.stop.bind(track);
    track.stop = () => { order.push(`${name} stopped`); stop(); };
    if (!sound) return stream;
    const heard = { kind: "audio", stop() { order.push(`${name} sound stopped`); } };
    return { getTracks: () => [track, heard], getVideoTracks: () => [track], getAudioTracks: () => [heard] };
  };
  const microphone = () => {
    const track = (window.mic = { kind: "audio", stop() { order.push("microphone stopped"); } });
    return { getTracks: () => [track], getVideoTracks: () => [], getAudioTracks: () => [track] };
  };
  const devices = {
    async getUserMedia(c) {
      asked.push(["user", c]);
      if (c.audio && refuse.microphone) throw new DOMException("not allowed", "NotAllowedError");
      if (window.slow) await window.slow;
      return c.audio ? microphone() : drawn(false, "camera");
    },
    async getDisplayMedia(c) { asked.push(["display", c]); return drawn(true, "screen"); },
  };
  Object.defineProperty(navigator, "mediaDevices", { value: devices });
  window.AudioContext = class {
    constructor(o) { order.push("context opened"); this.state = "running"; this.sampleRate = o.sampleRate; this.audioWorklet = { addModule: async () => {} }; }
    async setSinkId(id) { order.push(`speaker ${id}`); if (id === "gone") throw new DOMException("no such device", "NotFoundError"); }
    async resume() {}
    createMediaStreamSource() { return { connect() {} }; }
    async close() { this.state = "closed"; order.push("context closed"); }
  };
  window.AudioWorkletNode = class {
    constructor(_, kind) {
      let timer, port;
      const say = (data) => this.port.onmessage?.({ data });
      this.port = {
        postMessage: (m) => {
          if (m.port) {
            port = m.port;
            port.onmessage = () => {};
            let n = 0;
            timer = setInterval(() => port.postMessage(kind === "play" ? 1 : new Float32Array(480).map(() => 0.3 * Math.sin((2 * Math.PI * 440 * n++) / 48000))), 10);
          }
          if (m.end) { clearInterval(timer); port.close(); order.push(`${kind} ended`); setTimeout(() => say("ended"), 5); }
        },
      };
    }
    connect() {}
    disconnect() { order.push("node gone"); }
  };
};

const server = await startServer(25100 + Math.floor(Math.random() * 200) * 2);
const bad = [];
const check = (good, what) => { if (!good) bad.push(what); };
const same = (a, b, what) => check(JSON.stringify(a) === JSON.stringify(b), `${what}: ${JSON.stringify(a)} instead of ${JSON.stringify(b)}`);

for (const name of ["frames from the browser", "frames from a video element"]) {
  const browser = await launch("chromium");
  try {
    const join = async (page, options) => page.evaluate(async (options) => {
      const { Call } = await import("/calls.js");
      const { join } = await fetch("/join?room=5").then((r) => r.json());
      window.log = [];
      window.call = await Call.join({ join, host: "127.0.0.1", ...options, onEvent: (n, f) => { if (n !== "State") log.push([n, f]); } });
    }, options);
    const me = await openPage(browser, name, server, PRETENDED);
    if (name.includes("element")) await me.evaluate(() => { delete window.MediaStreamTrackProcessor; });
    const other = await openPage(browser, name, server);
    await join(me, {});
    await join(other, { synthetic: { hears: [440] } });

    await me.evaluate(async () => {
      // A steady tone is what every filter takes away.
      call.tune({ filter: "System", system_filter: false, gate: "Always", even_out: false });
      await call.openSound({ microphone: { device: "headset" }, speaker: "box" });
      await call.shareCamera({ device: "cam" });
      await call.shareScreen({ width: 1920, height: 1080, fps: 30 });
    });
    const asked = await me.evaluate(() => asked);
    check(!JSON.stringify(asked).includes("all"), `"all" was asked for: ${JSON.stringify(asked)}`);
    same(asked[0], ["user", { audio: { deviceId: { exact: "headset" }, channelCount: 1, echoCancellation: true, noiseSuppression: false, autoGainControl: false }, video: false }], `${name}, microphone`);
    check(asked[1][1].audio === false && asked[1][1].video.deviceId.exact === "cam", `${name}, camera: ${JSON.stringify(asked[1])}`);
    check(asked[2][0] === "display" && asked[2][1].audio.echoCancellation === false, `${name}, screen: ${JSON.stringify(asked[2])}`);

    // The other one hears the microphone and sees both pictures, through the real way of a page.
    const seat = await until(async () => (await other.evaluate(() => call.state()))?.people.find((p) => p.camera && p.live)?.seat, `${name}: the other one hears of camera and screen`);
    await other.evaluate((seat) => { call.show(seat, "Camera", "Large"); call.show(seat, "Live", "Large"); }, seat);
    const totals = {}, tones = [];
    await until(async () => {
      const { seen } = await other.evaluate(() => call.state());
      for (const p of seen.pictures) totals[p.source] = (totals[p.source] ?? 0) + p.steps.length;
      tones.push(...seen.tones[440]);
      return totals.Camera > 30 && totals.Live > 30 && tones.filter((t) => t > 0.15).length > 10;
    }, `${name}: camera, screen and microphone arrive`);

    // The microphone goes away: everything is closed, then opened again with what the system prefers.
    await me.evaluate(() => { window.order = []; mic.onended(); });
    await until(() => me.evaluate(() => asked.length === 4), `${name}: the microphone is asked for again`);
    same(await me.evaluate(() => asked[3][1].audio.deviceId ?? null), null, `${name}, after a loss`);
    same(await me.evaluate(() => order.slice(0, 9)), ["play ended", "node gone", "record ended", "node gone", "record ended", "node gone", "microphone stopped", "context closed", "context opened"], `${name}, order of closing`);

    // The server takes the right to show pictures away: camera and screen go dark at once.
    await me.evaluate(() => { window.order = []; });
    const mine = (await me.evaluate(() => call.state())).seat;
    await server.get(`/change?seat=${mine}&camera=0&live=0`);
    await until(() => me.evaluate(() => order.includes("camera stopped") && order.includes("screen stopped") && order.includes("screen sound stopped")), `${name}: camera and screen stop without the right`);

    // Leaving while the browser still asks the person: what comes later is closed again.
    await me.evaluate(async () => {
      let go;
      window.slow = new Promise((r) => { go = r; });
      const opening = call.openSound({});
      while (asked.length < 5) await new Promise((r) => setTimeout(r, 10));
      const leaving = call.leave();
      window.order = [];
      go();
      await Promise.all([opening, leaving]);
    });
    check(await me.evaluate(() => order.includes("microphone stopped")), `${name}: a microphone that came too late stays open`);

    // Without a microphone people still listen, and hear why.
    await me.evaluate(() => { window.slow = null; refuse.microphone = true; });
    await join(me, {});
    await me.evaluate(() => call.openSound({ microphone: {} }));
    check(await me.evaluate(() => log.some(([n, f]) => n === "Trouble" && f.what === "microphone" && f.why.startsWith("NotAllowedError"))), `${name}: nobody says that the microphone is not allowed`);
    check(await me.evaluate(() => call.sound?.context?.state === "running"), `${name}: without a microphone nothing is heard`);
    await me.evaluate(() => call.leave());
    check(await me.evaluate(() => order.at(-1) === "context closed"), `${name}: the loudspeaker stays open`);
    check((await other.evaluate(() => window.touched ?? [])).length === 0, `${name}: the synthetic call touched a device`);
  } catch (e) { bad.push(e.message); } finally { await browser.close(); }
}
await server.stop();
console.log(bad.length ? `bad:\n  ${bad.join("\n  ")}` : "ok");
process.exitCode = bad.length ? 1 : 0;
