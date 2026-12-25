// A camera with an effect in a call: the other side sees the backdrop and the person, and never the room.
//   node media/web/test/veil.mjs [--element]
// The camera is a drawn person in front of a striped wall; no device is opened. Only in Chromium,
// because Firefox asks the sound service of the machine for the stream of a canvas. `--element` takes
// Firefox's way to read a camera, through a video element.
import { launch, openPage, startServer, sleep, until } from "./lib.mjs";

const names = ["chromium", "chromium"];
const server = await startServer(26000 + Math.floor(Math.random() * 200) * 2);
const browsers = [], bad = [];
const check = (good, what) => { console.log(`${good ? "ok" : "BAD"}: ${what}`); if (!good) bad.push(what); };

// Runs in the page: draws a camera picture 30 times a second.
const film = () => {
  const c = document.createElement("canvas");
  Object.assign(c, { width: 1280, height: 720 });
  const pen = c.getContext("2d");
  const spot = (color, x, y, rx, ry) => { pen.fillStyle = color; pen.beginPath(); pen.ellipse(x * 1280, y * 720, rx * 1280, ry * 720, 0, 0, 7); pen.fill(); };
  setInterval(() => {
    for (let i = 0; i < 16; i++) { pen.fillStyle = i % 2 ? "rgb(204,191,179)" : "rgb(89,102,77)"; pen.fillRect(i * 80, 0, 80, 720); }
    spot("rgb(38,51,115)", 0.5, 1.02, 0.27, 0.4);
    spot("rgb(217,153,128)", 0.5, 0.6, 0.045, 0.1);
    spot("rgb(217,153,128)", 0.5, 0.36, 0.085, 0.21);
    spot("rgb(38,26,20)", 0.5, 0.26, 0.096, 0.12);
  }, 33);
  return c.captureStream(30);
};

try {
  const pages = [];
  for (const name of names) { browsers.push(await launch(name)); pages.push(await openPage(browsers.at(-1), name, server)); }
  await Promise.all(pages.map((page) => page.evaluate(async () => {
    const { Call } = await import("/calls.js");
    window.log = [];
    const { join } = await fetch("/join?room=1").then((r) => r.json());
    window.call = await Call.join({ join, host: "127.0.0.1", synthetic: {}, onEvent: (name, fields) => { if (name !== "State") log.push([name, fields]); } });
    window.screen_ = Object.assign(document.createElement("canvas"), { width: 1280, height: 720 });
    window.look = async (points) => {
      const copy = new OffscreenCanvas(1280, 720), pen = copy.getContext("2d", { willReadFrequently: true });
      pen.drawImage(screen_, 0, 0, 1280, 720);
      return points.map(([x, y]) => [...pen.getImageData(x, y, 1, 1).data].slice(0, 3));
    };
  })));
  const [me, other] = pages;
  await until(async () => (await other.evaluate(() => call.state()))?.people.length, "both in the call");
  if (process.argv.includes("--element")) await me.evaluate(() => { delete window.MediaStreamTrackProcessor; });
  await me.evaluate(`window.stream = (${film})(); call.behind("Sea"); call.share("Camera", stream, 30, "Sea");`);
  const seat = await until(async () => { const s = await other.evaluate(() => call.state()); return s.people[0].camera && s.people[0].seat; }, "a camera");
  await other.evaluate((seat) => call.show(seat, "Camera", "Large", screen_), seat);
  // Every picture that arrives is looked at, from the first one on.
  const seen = [];
  for (let i = 0; i < 60; i++) { seen.push(await other.evaluate(() => look([[40, 60], [120, 60], [640, 330], [1200, 100]]))); await sleep(100); }
  const there = seen.filter(([a, b]) => a[0] + a[1] + a[2] > 0);
  if (!there.length) for (const p of pages) console.log(JSON.stringify(await p.evaluate(async () => ({ log, state: await call.state() }))).slice(0, 1500));
  const near = (a, b, most) => a.every((x, i) => Math.abs(x - b[i]) <= most);
  check(there.length > 30, `pictures arrive (${there.length} of 60 looks)`);
  // Both stripes of the wall are the sea now.
  check(there.every(([a, b]) => near(a, b, 12) && a[2] > a[0] + 20), `the wall is never seen, but ${there.at(-1)?.[0]}`);
  check(near(there.at(-1)[2], [217, 153, 128], 25), `the face is as it was: ${there.at(-1)[2]}`);
  await me.evaluate(() => call.behind("Blur"));
  await sleep(1500);
  const [dark, light, face] = await other.evaluate(() => look([[74, 200], [86, 200], [640, 330]]));
  check(near(dark, light, 25), `no edge of the wall is left: ${dark} beside ${light}, once 89,102,77 beside 204,191,179`);
  check(near(face, [217, 153, 128], 25), "the face stays");
  // Without an effect and with one again, while the camera is on: the others go on seeing it.
  const wall = [[40, 60], [120, 60]], goes = async (what, test) => check(await until(async () => test(await other.evaluate((p) => look(p), wall)), what).catch(() => false), what);
  await me.evaluate(() => call.behind("Off"));
  await goes("without an effect the wall is there", ([a, b]) => near(a, [89, 102, 77], 25) && near(b, [204, 191, 179], 25));
  await me.evaluate(() => call.behind("Sea"));
  await goes("with an effect again it is gone", ([a, b]) => near(a, b, 12) && a[2] > a[0] + 20);
  check(await me.evaluate(() => call.shared.Camera?.getTracks().every((t) => t.readyState === "live")), "the camera is still on");
  // Another camera in the place of this one.
  await me.evaluate(() => { const c = Object.assign(document.createElement("canvas"), { width: 1280, height: 720 }), pen = c.getContext("2d"); setInterval(() => { pen.fillStyle = "rgb(200,40,40)"; pen.fillRect(0, 0, 1280, 720); }, 33); call.behind("Off"); call.stopSharing("Camera"); call.share("Camera", c.captureStream(30), 30, "Off"); });
  await goes("another camera takes its place", ([a]) => a[0] > 150 && a[1] < 90);
  await me.evaluate(`window.stream = (${film})(); call.behind("Sea"); call.share("Camera", stream, 30, "Sea");`);
  await sleep(1000);
  // An effect that fails takes the camera with it.
  await me.evaluate(() => call.veil.postMessage(["Pictures", { track: 1 }]));
  await until(() => me.evaluate(() => log.some(([n, f]) => n === "Trouble" && f.what === "background" && f.why === "Broken")), "the end of the effect");
  await until(async () => !(await other.evaluate(() => call.state())).people[0].camera, "the camera goes off");
  check(await me.evaluate(() => stream.getTracks().every((t) => t.readyState === "ended")), "the device is let go");
  for (const p of pages) for (const [n, f] of await p.evaluate(() => log)) if (n === "Trouble" && f.what !== "background") check(false, `${n} ${JSON.stringify(f)}`);
} catch (e) { bad.push(e.message); console.log(e.message); } finally { for (const b of browsers) await b.close(); }
await server.stop();
process.exitCode = bad.length ? 1 : 0;
