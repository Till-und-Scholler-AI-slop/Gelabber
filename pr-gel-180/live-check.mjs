/* Lena (web client) with Jonas' and Mira's cameras: hide, reconnect, reset, options, full screen. */
import { readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { spawn } from "node:child_process";
const [,, web, fixturePath, base, out, browserPath] = process.argv;
const require = createRequire(web + "/package.json");
const { chromium } = require("playwright");
const fx = JSON.parse(await readFile(fixturePath, "utf8"));
const call = spawn(process.execPath, [web + "/scripts/parity/gel180-call.tmp.mjs", "Sofa", "jonas:camera,mira:camera:muted,tom"], { stdio: ["ignore", "pipe", "inherit"], env: { ...process.env, GELABBER_PARITY_FIXTURE: fixturePath, GELABBER_PARITY_BROWSER: browserPath } });
await new Promise((ok, no) => { let t = ""; call.stdout.on("data", (c) => { t += c; if (t.includes("in the call")) ok(); }); call.on("exit", () => no(new Error("call ended"))); });
const b = await chromium.launch({ executablePath: browserPath, args: ["--use-fake-device-for-media-stream", "--use-fake-ui-for-media-stream", "--autoplay-policy=no-user-gesture-required"] });
const ctx = await b.newContext({ baseURL: base, viewport: { width: 1280, height: 800 }, permissions: ["microphone", "camera"], locale: "de-DE" });
ctx.setDefaultTimeout(15000);
const s = await (await ctx.request.get("/api/auth/session")).json();
const l = await ctx.request.post("/api/auth/login", { data: { email: fx.users.lena.email, password: fx.password }, headers: { "X-CSRF-Token": s.csrf_token } });
if (!l.ok()) throw new Error("login " + l.status());
await ctx.addInitScript(() => {
  localStorage.setItem("gelabber.desktopApp.offered", "1");
  const N = window.RTCPeerConnection; window.__pcs = [];
  window.RTCPeerConnection = class extends N { constructor(...a) { super(...a); window.__pcs.push(this); } };
});
const p = await ctx.newPage();
const ws = [];
p.on("websocket", (w) => { if (w.url().includes("media")) { w.on("framesent", (f) => { const t = String(f.payload); if (t.includes('"w"')|| t.includes('"capabilities"')) ws.push("sent " + t.slice(0, 110)); }); w.on("framereceived", (f) => { const t = String(f.payload); if (t.includes("hideCameras")) ws.push("j says hideCameras"); }); } });
const video = async () => p.evaluate(async () => {
  let streams = 0, bytes = 0;
  for (const pc of window.__pcs) { if (pc.connectionState === "closed") continue;
    for (const r of (await pc.getStats()).values()) if (r.type === "inbound-rtp" && r.kind === "video") { streams++; bytes += r.bytesReceived; window.__per = { ...window.__per, [r.ssrc]: [r.mid, r.bytesReceived, r.framesDecoded] }; } }
  return { streams, bytes };
});
const rate = async (label) => { const a = await video(); await p.waitForTimeout(2500); const c = await video(); console.log(label.padEnd(34), "inbound video streams:", c.streams, "| kbit/s:", Math.round(Math.max(0, c.bytes - a.bytes) * 8 / 2500)); console.log("   ", JSON.stringify(await p.evaluate(() => { const q = window.__per; window.__per = {}; return q; }))); return c; };
const shot = (n) => p.screenshot({ path: `${out}/w-${n}.png` });
const cameraOn = async () => { await p.getByRole("button", { name: "Kamera", exact: true }).first().click(); await p.getByRole("dialog").getByRole("button", { name: "Kamera einschalten", exact: true }).click(); };
const join = async () => { await p.goto(`/s/${fx.servers.home.id}/c/${fx.servers.home.channels.Sofa}`, { waitUntil: "load" });
  const enter = p.getByRole("button", { name: "Beitreten", exact: true }).first(), leave = p.getByRole("button", { name: /Verlassen/ }).first();
  await enter.or(leave).first().waitFor();
  const asked = await enter.isVisible(); if (asked) await enter.click(); console.log(asked ? "(joined by button)" : "(the client rejoined by itself)");
  await leave.waitFor(); await p.waitForTimeout(4000); };
try {
  await join();
  console.log("buttons named Kamera:", JSON.stringify(await p.getByRole("button", { name: /Kamera/ }).evaluateAll((l) => l.map((e) => e.getAttribute("aria-label") ?? e.textContent))));
  await cameraOn();
  await p.waitForTimeout(2500);
  await rate("both cameras shown"); await shot("1-shown");
  const menu = async (entry) => { await p.getByRole("button", { name: "Optionen für Jonas" }).first().click(); if (entry === "Kamera ausblenden") await p.waitForTimeout(400), await shot("2-menu"); await p.getByRole("button", { name: entry }).click(); await p.waitForTimeout(2000); };
  await menu("Kamera ausblenden");
  await rate("Jonas hidden"); await shot("3-hidden");
  ws.length = 0;
  await p.reload(); await join();
  await rate("after reload and rejoin"); console.log(ws.slice(0, 4).join("\n"));
  await menu("Kamera einblenden");
  await rate("Jonas shown again");
  await menu("Kamera ausblenden"); await p.keyboard.press("Escape");
  if (!(await p.getByRole("button", { name: "Kamera", exact: true, pressed: true }).count())) await cameraOn();
  await p.waitForTimeout(2000);
  await p.getByRole("button", { name: "Bühne anpassen" }).click();
  await p.waitForTimeout(300); await shot("4-menu"); await p.getByRole("menuitemcheckbox", { name: "Eigenes Bild ausblenden" }).click();
  await p.getByRole("menuitemcheckbox", { name: "Nur Personen mit Bild" }).click();
  await p.waitForTimeout(600); await shot("4-options");
  console.log("call bar camera still on:", await p.getByRole("button", { name: "Kamera", exact: true, pressed: true }).count());
  console.log("left-out line:", await p.locator(".voice-stage-left-out").innerText());
  await p.getByRole("menuitem", { name: "Bühne im Vollbild" }).click();
  await p.waitForTimeout(800); await p.mouse.move(500, 300); await p.waitForTimeout(300); await shot("5-full");
  console.log("full screen:", await p.evaluate(() => document.fullscreenElement?.className));
  await p.getByRole("button", { name: "Vollbild beenden" }).click(); await p.waitForTimeout(500);
  console.log("left by the button:", await p.evaluate(() => document.fullscreenElement === null));
} catch (e) { await shot("error"); throw e; } finally { await b.close(); call.kill("SIGTERM"); }
process.exit(0);
