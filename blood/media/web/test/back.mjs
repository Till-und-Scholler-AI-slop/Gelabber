// The server dies in the middle of a call and starts anew: the pages come back by themselves, with
// voices and cameras.
//   node media/web/test/back.mjs [chromium,chromium] [--ws]
import { launch, openPage, startServer, sleep } from "./lib.mjs";

const names = (process.argv.slice(2).find((a) => !a.startsWith("-")) ?? "chromium,chromium").split(",");
const ws = process.argv.includes("--ws");
const http = 25600 + Math.floor(Math.random() * 200) * 2;
const VOICES = [440, 620];
let server = await startServer(http);
const browsers = [], bad = [];
const check = (good, what) => { if (!good) bad.push(what); };

try {
  const pages = [];
  for (const name of names) {
    browsers.push(await launch(name));
    pages.push(await openPage(browsers.at(-1), name, server));
  }
  await Promise.all(pages.map((page, i) => page.evaluate(async ([hears, voice, ws]) => {
    const { Call } = await import("/calls.js");
    const ticket = () => fetch("/join?room=1").then((r) => r.json());
    window.log = [];
    const show = async () => { for (const p of (await call.state())?.people ?? []) if (p.camera) call.show(p.seat, "Camera", "Large"); };
    window.call = await Call.join({
      join: (await ticket()).join, host: "127.0.0.1", detour: ws,
      synthetic: { voice, hears, camera: { width: 640, height: 360, fps: 30 } },
      onEvent: async (name) => {
        if (name === "State") return;
        log.push(name);
        if (name === "NeedsTicket") ticket().then(({ join }) => call.renew(join), () => {});
        if (name === "Changed") setTimeout(show, 50);
      },
    });
    call.tune({ filter: "System", gate: "Always", even_out: false });
    call.pretend("Camera", { width: 640, height: 360, fps: 30 });
  }, [VOICES, VOICES[i], ws])));
  const well = async (when) => {
    await Promise.all(pages.map((p) => p.evaluate(() => call.state())));
    await sleep(3000);
    for (const [i, p] of pages.entries()) {
      const s = await p.evaluate(() => call.state());
      const tone = s?.seen.tones[VOICES[1 - i]] ?? [];
      const steady = tone.filter((l) => l > 0.15).length / tone.length;
      const fps = (s?.seen.pictures.find((x) => x.seat === s.people[0]?.seat)?.steps.length ?? 0) / 3;
      if (process.env.STATE) console.log(JSON.stringify({ ...s, seen: s?.seen.pictures.map((x) => [x.seat, x.source, x.steps.length]) }));
      console.log(`${when}, ${names[i]}: hears the other ${Math.round(steady * 100)} % of the time, sees ${fps.toFixed(1)} pictures a second, ${s?.links.Main}`);
      check(steady > 0.9 && fps > 15, `${names[i]} is not well ${when}`);
    }
  };
  await sleep(3000);
  await well("before");
  server.kill();
  // Longer than the server keeps a seat, so that the question for a ticket comes from the clock.
  await sleep(process.argv.includes("--short") ? 2000 : 8000);
  server = await startServer(http);
  const began = Date.now();
  let there = false;
  while (!there && Date.now() - began < 30_000) {
    await sleep(200);
    const states = await Promise.all(pages.map((p) => p.evaluate(() => call.state())));
    there = states.every((s) => s?.links.Main && s.seat && s.people.length === 1 && s.people[0].camera);
  }
  console.log(`back after ${Date.now() - began} ms`);
  check(there, "they did not come back");
  await sleep(1500);
  await well("after");
  if (!ws) for (const [i, p] of pages.entries()) check((await p.evaluate(() => call.state())).links.Main === "webtransport" || names[i] === "webkit", `${names[i]} came back over WebSocket`);
  for (const p of pages) console.log(`  ${(await p.evaluate(() => log)).join(" ")}`);
} catch (e) { bad.push(e.message); } finally { for (const b of browsers) await b.close(); }
await server.stop();
console.log(bad.length ? `bad:\n  ${bad.join("\n  ")}` : "ok");
process.exitCode = bad.length ? 1 : 0;
