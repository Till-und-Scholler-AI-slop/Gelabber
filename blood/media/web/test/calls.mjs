// Three browsers in one call through the real server: everybody hears and sees everybody.
//   node media/web/test/calls.mjs [chromium,firefox,webkit] [--ws]
import { launch, openPage, startServer, at, sleep } from "./lib.mjs";

const names = (process.argv.slice(2).find((a) => !a.startsWith("-")) ?? "chromium,firefox,webkit").split(",");
const ws = process.argv.includes("--ws");
const VOICES = [440, 620, 830];
const server = await startServer(24600 + Math.floor(Math.random() * 200) * 2);
const browsers = [], bad = [];
const check = (good, what) => { if (!good) bad.push(what); };

try {
  const pages = [];
  for (const name of names) {
    const browser = await launch(name);
    browsers.push(browser);
    pages.push(await openPage(browser, name, server));
  }
  // Where the sound service of a Mac hangs, WebKit has no H.264, because its graphics process waits
  // for that service. VP8 works without that process.
  const codec = names.includes("webkit") ? "Vp8" : undefined;
  await Promise.all(pages.map((page, i) => page.evaluate(async ([hears, voice, ws, codec]) => {
    const { Call } = await import("/calls.js");
    const { join } = await fetch("/join?room=1").then((r) => r.json());
    window.log = [];
    const began = performance.now();
    window.call = await Call.join({
      join, host: "127.0.0.1", detour: ws,
      synthetic: { voice, hears, codec, camera: { width: 1280, height: 720, fps: 30 } },
      onEvent: (name, f) => { if (name !== "State") log.push([Math.round(performance.now() - began), name, f]); },
    });
    // A steady tone is what every filter takes away.
    call.tune({ filter: "System", gate: "Always", even_out: false });
    call.pretend("Camera", { width: 1280, height: 720, fps: 30 });
  }, [VOICES.slice(0, names.length), VOICES[i], ws, codec])));

  const seatOf = [];
  for (let k = 0; k < 40; k++) {
    await sleep(250);
    const states = await Promise.all(pages.map((p) => p.evaluate(() => call.state())));
    states.forEach((s, i) => (seatOf[i] = s.seat));
    if (states.every((s) => s.seat && s.people.length === names.length - 1 && s.people.every((p) => p.camera))) break;
  }
  // Without a canvas in WebKit, whose graphics process first asks the sound service of the Mac and
  // waits for ever when that hangs. The pictures are read before the canvas either way.
  await Promise.all(pages.map((p, i) => p.evaluate(async (canvas) => {
    for (const { seat } of (await call.state()).people) call.show(seat, "Camera", "Large", canvas ? document.body.appendChild(document.createElement("canvas")) : undefined);
  }, names[i] !== "webkit")));
  await sleep(4000);
  await Promise.all(pages.map((p) => p.evaluate(() => call.state())));
  const SECONDS = 5;
  await sleep(SECONDS * 1000);
  const states = await Promise.all(pages.map((p) => p.evaluate(() => call.state())));

  states.forEach((s, i) => {
    const me = names[i];
    console.log(`${me}: ${s.links.Main} and ${s.links.Sound}, may send ${Math.round(s.bits / 1000)} kbit/s of pictures`);
    check(s.links.Main === (ws ? "websocket" : "webtransport") && s.links.Sound === s.links.Main, `${me} is connected by ${s.links.Main} and ${s.links.Sound}`);
    for (const k of names.keys()) {
      const level = s.seen.tones[VOICES[k]];
      const steady = level.filter((l) => l > 0.15).length / level.length;
      if (k === i) { check(at(level, 0.95) < 0.02, `${me} hears itself`); continue; }
      const h = s.hearing.find((x) => x.seat === seatOf[k]);
      console.log(`  hears ${names[k]}: ${Math.round(h?.way_us / 1000)} ms, there ${Math.round(steady * 100)} % of the time, made up ${h?.made_up} of ${h?.played}`);
      check(steady > 0.95, `${me} hears ${names[k]} only ${Math.round(steady * 100)} % of the time`);
      check(h?.way_us > 0 && h.way_us < 250_000, `${me} hears ${names[k]} after ${h?.way_us} us`);
      const p = s.seen.pictures.find((x) => x.seat === seatOf[k]);
      const fps = (p?.steps.length ?? 0) / SECONDS;
      const back = p?.steps.filter((x, j) => j && x <= p.steps[j - 1]).length;
      console.log(`  sees ${names[k]}: ${fps.toFixed(1)} pictures a second of ${p?.width} x ${p?.height}, ${Math.round(at(p?.ways ?? [], 0.5) / 1000)} ms, 95 % ${Math.round(at(p?.ways ?? [], 0.95) / 1000)}`);
      check(fps > 15, `${me} sees ${fps} pictures a second of ${names[k]}`);
      check(back === 0, `${me} sees ${names[k]} go back ${back} times`);
      check(p?.width >= 640, `${me} sees ${names[k]} only ${p?.width} wide`);
    }
  });

  // One is silenced by the server, one leaves.
  await server.get(`/change?seat=1&speak=0`);
  await pages.at(-1).evaluate(() => call.leave());
  await sleep(700);
  const news = await server.get("/news");
  check(news.some((n) => n.Left?.why === "Left"), "the main server did not hear that somebody left");
  const logs = await Promise.all(pages.map((p) => p.evaluate(() => [log, window.touched ?? []])));
  logs.forEach(([log, touched], i) => {
    check(!touched.length, `${names[i]} touched ${touched}`);
    for (const [t, name, f] of log) if (["Trouble", "Detour", "Joined", "Broken"].includes(name)) console.log(`  ${names[i]} after ${t} ms: ${name} ${JSON.stringify(f)}`);
    if (i < names.length - 1) check(log.some(([, name]) => name === "Gone"), `${names[i]} did not see that somebody left`);
  });
  check(logs.some(([log]) => log.some(([, name, f]) => name === "Rights" && !f.speak)), "nobody was told that they may not speak");
} finally {
  for (const b of browsers) await b.close();
  await server.stop();
}
console.log(bad.length ? `bad:\n  ${bad.join("\n  ")}` : "ok");
process.exitCode = bad.length ? 1 : 0;
