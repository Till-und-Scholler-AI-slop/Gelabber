// Local native AudioWorklet/recording acceptance. Start Vite on 5179 first.
// Firefox runs an AudioContext only with an audio output: on Linux a sound
// server such as PulseAudio (GEL-417); Chromium runs it without one.
/* global process, console, window, document, URL, navigator, RTCPeerConnection, setTimeout */
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { chromium, firefox } from "playwright";
import { settle } from "./e2e/expected-failures.mjs";
import { missing } from "./prerequisite.mjs";

// Known failures, each under the issue that ends it (e2e/expected-failures.mjs).
const EXPECTED_FAILURES = {};
const passed = [];
const failed = [];
const url = new URL(process.env.GELABBER_AUDIO_URL ?? "http://127.0.0.1:5179");
assert.ok(["127.0.0.1", "localhost", "[::1]"].includes(url.hostname));
const results = [];
const engines = [chromium];
if (process.platform !== "linux" || soundServer()) engines.push(firefox);
else missing("a sound server for Firefox (`pactl info` failed)");
for (const engine of engines) {
  const browser = await engine.launch(
    engine === chromium
      ? {
          args: [
            "--use-fake-device-for-media-stream",
            "--use-fake-ui-for-media-stream",
          ],
        }
      : {
          firefoxUserPrefs: {
            "media.navigator.streams.fake": true,
            "media.navigator.permission.disabled": true,
          },
        },
  );
  const errors = [];
  try {
    const page = await browser.newPage({
      viewport: { width: 390, height: 844 },
      locale: "de-DE",
    });
    page.on("pageerror", (error) => errors.push(error.message));
    await page.route("**/audio-processing-smoke", (route) =>
      route.fulfill({
        contentType: "text/html",
        body: `<!doctype html><html><meta name="viewport" content="width=device-width, initial-scale=1"><body style="padding:16px"><div id="settings"></div><button id="probe">DSP probe</button><button id="play">Play comparison</button><script type="module">
      import RefreshRuntime from '/@react-refresh'; RefreshRuntime.injectIntoGlobalHook(window); window.$RefreshReg$=()=>{};window.$RefreshSig$=()=>(type)=>type;window.__vite_plugin_react_preamble_installed__=true;
      await import('/src/index.css');
      const {default:React}=await import('/node_modules/.vite/deps/react.js');const {default:{createRoot}}=await import('/node_modules/.vite/deps/react-dom_client.js');
      const formSource=await fetch('/src/voice/VoiceSettings.tsx').then(response=>response.text());
      // Match Vite's current HMR-qualified dependencies so the form and probe share one store.
      const dependency=(name)=>import(formSource.match(new RegExp('from "(/src/voice/'+name+'\\\\.ts[^"]*)"'))[1]);
      const {MediaSettingsForm}=await import('/src/voice/VoiceSettings.tsx');const settings=await dependency('settings');const processing=await dependency('audioProcessing');
      window.settings=settings;window.processing=processing;
      // The call sounds link to the notification settings (GEL-247), so the form renders in a router, as in the app.
      const linkSource=await fetch('/src/voice/CallSoundSettings.tsx').then(response=>response.text());
      const router=await import(linkSource.match(/from "(\\/node_modules\\/\\.vite\\/deps\\/@tanstack_react-router\\.js[^"]*)"/)[1]);
      const routes=router.createRootRoute({component:()=>React.createElement(MediaSettingsForm,{section:'all'})});
      window.settingsRoot=createRoot(document.querySelector('#settings'));
      window.settingsRoot.render(React.createElement(router.RouterProvider,{router:router.createRouter({routeTree:routes,history:router.createMemoryHistory()})}));
      document.querySelector('#probe').onclick=async()=>{try{const result=await processing.captureMicrophone(c=>navigator.mediaDevices.getUserMedia(c), settings.useMediaSettings.getState());window.captured=result;window.audioProbe=result.processor.info;}catch(e){window.audioProbe={error:e.message};}};
      document.querySelector('#play').onclick=()=>document.querySelector('audio').play().then(()=>window.played=true);
      window.ready=true;
    </script></body></html>`,
      }),
    );
    await page.goto(url.origin);
    await page.waitForFunction(
      () => document.querySelector("#root")?.childElementCount > 0,
    );
    await page.goto(`${url.origin}/audio-processing-smoke`);
    await page.waitForFunction(() => window.ready);
    await page.evaluate(() => {
      const capture = navigator.mediaDevices.getUserMedia.bind(
        navigator.mediaDevices,
      );
      window.captures = [];
      navigator.mediaDevices.getUserMedia = async (constraints) => {
        const stream = await capture(constraints);
        window.captures.push(stream);
        return stream;
      };
      const revoke = URL.revokeObjectURL.bind(URL);
      window.revokedClips = [];
      URL.revokeObjectURL = (clip) => {
        window.revokedClips.push(clip);
        revoke(clip);
      };
    });
    // Economy mode stored with the legacy phone quality still shows as on.
    await page.evaluate(() =>
      window.settings.useMediaSettings
        .getState()
        .patch({ economyMode: true, quality: "phone" }),
    );
    await page
      .getByRole("switch", { name: "Sparmodus", checked: true })
      .waitFor();
    await page.evaluate(() =>
      window.settings.useMediaSettings
        .getState()
        .patch({ economyMode: false, videoUploadLimit: 12_000_000 }),
    );
    // The upload group names the video limit; the audio has no limit of
    // Gelabber's then.
    assert.equal(
      await page
        .getByLabel("Eigenes gemeinsames Video-Limit (Mbit/s)", {
          exact: true,
        })
        .inputValue(),
      "12",
    );
    await page.evaluate(() =>
      window.settings.useMediaSettings
        .getState()
        .patch({ videoUploadLimit: 0 }),
    );
    await page
      .getByRole("radio", { name: "Ohne Limit", exact: true, checked: true })
      .waitFor();
    await page.click("#probe");
    await page.waitForFunction(() => window.audioProbe);
    const enhanced = await page.evaluate(() => window.audioProbe);
    assert.equal(enhanced.actual, "enhanced", JSON.stringify(enhanced));
    assert.equal(enhanced.sampleRate, 48000);
    assert.equal(enhanced.channels, 1);
    await page.evaluate(() => {
      window.captured.processor.dispose();
      window.captured.raw.getTracks().forEach((t) => t.stop());
      window.audioProbe = null;
      window.settings.useMediaSettings
        .getState()
        .patch({ processingMode: "original", echoCancellation: false });
    });
    await page.click("#probe");
    await page.waitForFunction(() => window.audioProbe);
    const original = await page.evaluate(() => window.audioProbe);
    assert.equal(original.actual, "original");
    assert.equal(original.noiseSuppression, false);
    assert.equal(original.autoGainControl, false);
    // Enhanced voice: Strong (GEL-28): DeepFilterNet3 builds in a worker,
    // runs in the worklet and reports its time per 10 ms block.
    await page.evaluate(() => {
      window.captured.processor.dispose();
      window.captured.raw.getTracks().forEach((t) => t.stop());
      window.audioProbe = null;
      window.settings.useMediaSettings
        .getState()
        .patch({ processingMode: "strong", echoCancellation: true });
    });
    await page.click("#probe");
    await page.waitForFunction(() => window.audioProbe, null, {
      timeout: 60_000,
    });
    const strongStart = await page.evaluate(() => ({ ...window.audioProbe }));
    assert.equal(strongStart.actual, "strong", JSON.stringify(strongStart));
    assert.equal(strongStart.sampleRate, 48000);
    await page.waitForFunction(
      () =>
        window.captured.processor.info.strong?.dfnMs !== null ||
        window.captured.processor.info.strong?.fallback,
      null,
      { timeout: 15_000 },
    );
    // Long enough for the load monitor's first verdict (1 s + 3 s).
    await page.waitForTimeout(5_000);
    const strong = await page.evaluate(() =>
      JSON.parse(JSON.stringify(window.captured.processor.info)),
    );
    assert.notEqual(strong.strong.fallback, "error", JSON.stringify(strong));
    assert.equal(typeof strong.strong.dfnMs, "number");
    await page.evaluate(() => {
      window.captured.processor.dispose();
      window.captured.raw.getTracks().forEach((t) => t.stop());
      window.settings.useMediaSettings
        .getState()
        .patch({ processingMode: "enhanced" });
    });
    await page
      .getByRole("button", { name: "Mikrofon testen", exact: true })
      .click();
    await page
      .getByRole("button", { name: "Test starten", exact: true })
      .click();
    await page.waitForFunction(() =>
      document.body.textContent.includes("Standard"),
    );
    await page.getByRole("button", { name: "Aufnahme starten" }).click();
    await page.waitForTimeout(1200);
    await page
      .getByRole("button", { name: "Aufnahme beenden", exact: true })
      .click();
    await page.waitForFunction(
      () => document.querySelectorAll('audio[src^="blob:"]').length === 2,
    );
    await page.evaluate(() => {
      const button = document.createElement("button");
      button.id = "local-play";
      button.textContent = "Play local clip";
      button.onclick = () =>
        document
          .querySelector("audio")
          .play()
          .then(() => (window.played = true));
      document.querySelector("dialog").append(button);
    });
    await page.click("#local-play");
    await page.waitForFunction(() => window.played);
    await page.waitForFunction(
      () => document.querySelector("audio").currentTime > 0.1,
    );
    await page.getByRole("button", { name: "Aufnahmen löschen" }).click();
    assert.equal(await page.locator("audio").count(), 0);
    await page
      .getByRole("dialog")
      .getByRole("button", { name: "Schließen", exact: true })
      .click();
    assert.equal(
      await page.evaluate(() =>
        window.captures.every((stream) =>
          stream
            .getAudioTracks()
            .every((track) => track.readyState === "ended"),
        ),
      ),
      true,
    );
    assert.equal(
      await page.evaluate(() => window.revokedClips.length >= 2),
      true,
    );
    assert.equal(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= window.innerWidth,
      ),
      true,
    );
    // The form shows the camera as well (GEL-170), until it closes.
    await page.evaluate(() => window.settingsRoot.unmount());
    await page.waitForFunction(() =>
      window.captures.every((stream) =>
        stream.getTracks().every((track) => track.readyState === "ended"),
      ),
    );
    assert.deepEqual(errors, []);
    const senderPriorities = await page.evaluate(async () => {
      const { prioritizeSender, readSenderPriority } =
        await import("/src/voice/mediaPriority.ts");
      const raw = await navigator.mediaDevices.getUserMedia({
        audio: true,
        video: true,
      });
      const pc = new RTCPeerConnection({ iceServers: [] }),
        other = new RTCPeerConnection({ iceServers: [] });
      const pendingLocal = [],
        pendingRemote = [];
      pc.onicecandidate = ({ candidate }) => {
        if (!candidate) return;
        if (other.remoteDescription)
          void other.addIceCandidate(candidate).catch(() => {});
        else pendingLocal.push(candidate);
      };
      other.onicecandidate = ({ candidate }) => {
        if (!candidate) return;
        if (pc.remoteDescription)
          void pc.addIceCandidate(candidate).catch(() => {});
        else pendingRemote.push(candidate);
      };
      try {
        const senders = raw.getTracks().map((track) => pc.addTrack(track, raw));
        await pc.setLocalDescription(await pc.createOffer());
        await other.setRemoteDescription(pc.localDescription);
        for (const candidate of pendingLocal)
          await other.addIceCandidate(candidate);
        await other.setLocalDescription(await other.createAnswer());
        await pc.setRemoteDescription(other.localDescription);
        for (const candidate of pendingRemote)
          await pc.addIceCandidate(candidate);
        const result = [];
        for (const sender of senders) {
          const parameters = sender.getParameters();
          if (sender.track.kind === "audio") {
            parameters.encodings[0].maxBitrate = 72_000;
            await sender.setParameters(parameters);
          }
          const before = sender.getParameters();
          await prioritizeSender(sender, sender.track.kind);
          const after = sender.getParameters();
          result.push({
            kind: sender.track.kind,
            readback: readSenderPriority(sender),
            networkSupported: Object.hasOwn(
              before.encodings[0],
              "networkPriority",
            ),
            capsPreserved:
              after.encodings[0].maxBitrate === before.encodings[0].maxBitrate,
            codecsPreserved:
              JSON.stringify(before.codecs) === JSON.stringify(after.codecs),
            noDefaultVideoCap:
              sender.track.kind !== "video" ||
              !Object.hasOwn(after.encodings[0], "maxBitrate"),
          });
        }
        for (let attempt = 0; attempt < 24; attempt++) {
          const outbound = Array.from((await pc.getStats()).values()).filter(
            (entry) => entry.type === "outbound-rtp",
          );
          if (
            ["audio", "video"].every((kind) =>
              outbound.some(
                (entry) => entry.kind === kind && entry.packetsSent > 0,
              ),
            )
          )
            return { senders: result, packetsFlowing: true };
          await new Promise((resolve) => setTimeout(resolve, 250));
        }
        return { senders: result, packetsFlowing: false };
      } finally {
        pc.close();
        other.close();
        raw.getTracks().forEach((track) => track.stop());
      }
    });
    assert.equal(senderPriorities.packetsFlowing, true);
    for (const sender of senderPriorities.senders) {
      const desired = sender.kind === "audio" ? "high" : "low";
      assert.equal(sender.readback.priority, desired);
      assert.equal(
        sender.readback.networkPriority,
        sender.networkSupported ? desired : null,
      );
      assert.equal(sender.capsPreserved, true);
      assert.equal(sender.codecsPreserved, true);
      assert.equal(sender.noDefaultVideoCap, true);
    }
    // Fresh document: corrupted/missing assets must visibly recapture browser filters.
    await page.reload();
    await page.waitForFunction(() => window.ready);
    await page.route("**/audio/rnnoise.wasm*", (route) =>
      route.fulfill({ status: 404, body: "missing" }),
    );
    await page.click("#probe");
    await page.waitForFunction(() => window.audioProbe);
    const fallback = await page.evaluate(() => window.audioProbe);
    assert.equal(fallback.actual, "browser");
    assert.match(fallback.message, /Browser(filter|-Modus)/);
    await page.evaluate(() => {
      window.captured.processor.dispose();
      window.captured.raw.getTracks().forEach((t) => t.stop());
    });
    // A missing DeepFilterNet3 module: Strong runs as Standard and says so.
    await page.unroute("**/audio/rnnoise.wasm*");
    await page.reload();
    await page.waitForFunction(() => window.ready);
    await page.route("**/audio/deepfilternet.wasm*", (route) =>
      route.fulfill({ status: 404, body: "missing" }),
    );
    await page.evaluate(() =>
      window.settings.useMediaSettings
        .getState()
        .patch({ processingMode: "strong" }),
    );
    await page.click("#probe");
    await page.waitForFunction(() => window.audioProbe, null, {
      timeout: 30_000,
    });
    const strongFallback = await page.evaluate(() =>
      JSON.parse(JSON.stringify(window.audioProbe)),
    );
    assert.equal(strongFallback.actual, "enhanced");
    assert.equal(strongFallback.strong.fallback, "load");
    assert.match(strongFallback.message, /Standard statt Stark/);
    await page.evaluate(() => {
      window.captured.processor.dispose();
      window.captured.raw.getTracks().forEach((t) => t.stop());
      window.settings.useMediaSettings
        .getState()
        .patch({ processingMode: "enhanced" });
    });
    results.push({
      browser: engine.name(),
      browserVersion: browser.version(),
      senderPriorities,
      enhanced,
      original,
      strong: {
        actual: strong.actual,
        message: strong.message,
        ...strong.strong,
      },
      strongFallback: strongFallback.message,
      fallback,
      localRecordingPlayback: true,
      mobileWidth: 390,
      physicalDevice: false,
    });
    passed.push(engine.name());
  } catch (error) {
    // The other browser still runs; settle() below decides.
    // An error in the page is often why a wait timed out.
    failed.push({
      name: engine.name(),
      message: [error.message, ...errors].join("; page error: "),
    });
  } finally {
    await browser.close();
  }
}
console.log(JSON.stringify(results, null, 2));
assert.deepEqual(settle(EXPECTED_FAILURES, { passed, failed }), []);

/** Whether a PulseAudio server (or PipeWire's) answers. */
function soundServer() {
  try {
    execFileSync("pactl", ["info"], { stdio: "ignore", timeout: 5_000 });
    return true;
  } catch {
    return false;
  }
}
