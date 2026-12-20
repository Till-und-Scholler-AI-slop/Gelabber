// Runs locally against a running Compose stack (`npm run test:browser-smoke`);
// CI no longer runs it. Each isolated browser context has
// its own account, WebSocket, media peer and cookie jar. Media travels through
// the running SFU and coturn; only camera and Live capture is synthetic.
/* global process, crypto, window, navigator, document, setInterval, clearInterval, console, URL */
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { mkdir, readFile } from "node:fs/promises";
import { setTimeout as pause } from "node:timers/promises";
import { promisify } from "node:util";
import { chromium } from "playwright";
import { withUdpLoss } from "./smoke-netem.mjs";
import { missing } from "./prerequisite.mjs";

const base = process.env.GELABBER_SMOKE_URL ?? "http://127.0.0.1";
const suffix = `${Date.now()}-${process.pid}`;
const password = `Smoke-${suffix}-password`;
const execFileAsync = promisify(execFile);
const browser = await chromium.launch({
  args: [
    "--use-fake-device-for-media-stream",
    "--use-fake-ui-for-media-stream",
    "--autoplay-policy=no-user-gesture-required",
  ],
});
const pages = [];

async function participant(name) {
  const context = await browser.newContext({
    permissions: ["camera", "microphone"],
    // The labels below are German; the app follows the browser's language.
    locale: "de-DE",
  });
  await context.addInitScript(() => {
    const NativePeer = window.RTCPeerConnection;
    window.__smokePeers = [];
    window.RTCPeerConnection = class extends NativePeer {
      constructor(config) {
        super({ ...config, iceTransportPolicy: "relay" });
        window.__smokePeers.push(this);
      }
    };
    navigator.mediaDevices.getDisplayMedia = async (constraints) => {
      const canvas = document.createElement("canvas");
      canvas.width = 1280;
      canvas.height = 720;
      const ctx = canvas.getContext("2d");
      let frame = 0;
      const timer = setInterval(() => {
        ctx.fillStyle = frame++ % 2 ? "#266ef1" : "#cf4f62";
        ctx.fillRect(0, 0, canvas.width, canvas.height);
      }, 100);
      const stream = canvas.captureStream(15);
      const video = stream.getVideoTracks()[0];
      const stopVideo = video.stop.bind(video);
      let sourceContext;
      if (constraints.audio) {
        sourceContext = new window.AudioContext();
        const destination = sourceContext.createMediaStreamDestination();
        const stereo = sourceContext.createChannelMerger(2);
        for (const [channel, frequency] of [440, 880].entries()) {
          const tone = sourceContext.createOscillator();
          const level = sourceContext.createGain();
          tone.frequency.value = frequency;
          level.gain.value = 0.05;
          tone.connect(level);
          level.connect(stereo, 0, channel);
          tone.start();
        }
        stereo.connect(destination);
        for (const track of destination.stream.getAudioTracks())
          stream.addTrack(track);
        await sourceContext.resume();
      }
      video.stop = () => {
        clearInterval(timer);
        void sourceContext?.close();
        stopVideo();
      };
      video.addEventListener("ended", () => {
        clearInterval(timer);
        void sourceContext?.close();
      });
      return stream;
    };
  });
  const page = await context.newPage();
  pages.push(page);
  await page.goto(`${base}/register`);
  await page.getByLabel("Name", { exact: true }).fill(name);
  await page
    .getByLabel("Benutzername")
    .fill(`user.${crypto.randomUUID().slice(0, 8)}`);
  await page
    .getByLabel("E-Mail-Adresse")
    .fill(
      `smoke-${name.toLowerCase().replace(/[^a-z0-9]+/g, "-")}-${suffix}@example.test`,
    );
  await page.getByLabel("Passwort", { exact: true }).fill(password);
  await page.getByRole("button", { name: "Registrieren" }).click();
  await page.waitForURL((url) => !url.pathname.includes("register"));
  return { context, page };
}

/** Waits for a playing video whose tile is named `name`, or, with `LIVE`,
 * for a playing Live on the stage (its caption has the LIVE badge). A camera
 * tile has no caption; its name is the figure's label (#521). */
const LIVE = "voice-live-caption";
async function remoteVideo(page, name) {
  await page.waitForFunction(
    ([label, live]) =>
      [...document.querySelectorAll("figure")].some((figure) => {
        const element = figure.querySelector("figcaption");
        const caption =
          element?.textContent ?? figure.getAttribute("aria-label") ?? "";
        const video = figure.querySelector("video");
        return (
          (label === live
            ? element?.classList.contains(live)
            : caption.includes(label)) &&
          video?.srcObject
            ?.getVideoTracks()
            .some((track) => track.readyState === "live") &&
          video.videoWidth > 0
        );
      }),
    [name, LIVE],
    { timeout: 45_000 },
  );
}

async function relaySelected(page) {
  await page.waitForFunction(
    async () => {
      for (const peer of window.__smokePeers ?? []) {
        const report = await peer.getStats();
        const transport = [...report.values()].find(
          (stat) => stat.type === "transport" && stat.selectedCandidatePairId,
        );
        const pair = transport && report.get(transport.selectedCandidatePairId);
        if (pair?.state !== "succeeded") continue;
        if (report.get(pair.localCandidateId)?.candidateType === "relay")
          return true;
      }
      return false;
    },
    null,
    { timeout: 30_000 },
  );
}

async function audioStats(page) {
  return page.evaluate(async () => {
    const peers = (window.__smokePeers ?? []).filter(
      (pc) => pc.connectionState === "connected",
    );
    if (!peers.length) return null;
    const report = new Map();
    for (const [index, pc] of peers.entries()) {
      for (const [id, stat] of await pc.getStats())
        report.set(`${index}:${id}`, stat);
    }
    const peer = peers.find((pc) =>
      pc.getSenders().some((sender) => sender.track?.kind === "audio"),
    );
    if (!peer) return null;
    const audio = [...report.values()].filter(
      (stat) => stat.kind === "audio" || stat.mediaType === "audio",
    );
    const sdp = peer.localDescription?.sdp ?? "";
    const opusPt = /^a=rtpmap:(\d+) opus\/48000/im.exec(sdp)?.[1];
    const fmtp = opusPt
      ? new RegExp(`^a=fmtp:${opusPt}\\s+([^\\r\\n]+)`, "im").exec(sdp)?.[1]
      : undefined;
    return {
      sent: audio
        .filter((stat) => stat.type === "outbound-rtp")
        .reduce((total, stat) => total + (stat.packetsSent ?? 0), 0),
      received: audio
        .filter((stat) => stat.type === "inbound-rtp")
        .reduce((total, stat) => total + (stat.packetsReceived ?? 0), 0),
      lost: audio
        .filter((stat) => stat.type === "inbound-rtp")
        .reduce((total, stat) => total + (stat.packetsLost ?? 0), 0),
      opusFecOffered: /(?:^|;)\s*useinbandfec=1(?:;|$)/i.test(fmtp ?? ""),
    };
  });
}

async function waitForAudio(page, threshold, timeoutMs = 30_000) {
  const deadline = Date.now() + timeoutMs;
  let stats;
  do {
    stats = await audioStats(page);
    if (
      stats?.opusFecOffered &&
      stats.sent > threshold.sent &&
      stats.received > threshold.received &&
      stats.lost >= (threshold.lost ?? 0)
    ) {
      return stats;
    }
    await pause(500);
  } while (Date.now() < deadline);
  throw new Error(
    `Audio did not reach ${JSON.stringify(threshold)}; last stats: ${JSON.stringify(stats)}`,
  );
}

async function mediaTc(...args) {
  const pid = process.env.GELABBER_SMOKE_MEDIA_PID;
  assert.match(pid ?? "", /^[1-9]\d*$/, "Media container PID is required");
  return execFileAsync("sudo", ["nsenter", "-t", pid, "-n", "tc", ...args]);
}

async function selectedSfuPorts(page) {
  const candidates = await page.evaluate(async () => {
    const selected = [];
    for (const peer of window.__smokePeers ?? []) {
      if (peer.connectionState !== "connected") continue;
      const report = await peer.getStats();
      const transport = [...report.values()].find(
        (s) => s.type === "transport" && s.selectedCandidatePairId,
      );
      const pair = transport && report.get(transport.selectedCandidatePairId);
      const remote = pair && report.get(pair.remoteCandidateId);
      if (pair?.state === "succeeded" && remote)
        selected.push({
          port: remote.port,
          protocol: remote.protocol,
          ipv6: (remote.address ?? remote.ip ?? "").includes(":"),
        });
    }
    return selected;
  });
  assert.ok(candidates.length > 0, "Missing selected SFU ICE candidates");
  for (const candidate of candidates) {
    assert.equal(candidate.protocol, "udp", "Netem smoke requires SFU UDP");
    assert.equal(
      candidate.ipv6,
      false,
      "Netem smoke requires the Compose IPv4 path",
    );
    assert.ok(
      Number.isInteger(candidate.port),
      "Missing selected SFU UDP port",
    );
  }
  return candidates.map((c) => c.port);
}

try {
  const a = await participant("Smoke A");
  await a.page
    .getByRole("button", { name: "Server erstellen" })
    .first()
    .click();
  const serverDialog = a.page.getByRole("dialog", { name: "Server erstellen" });
  await serverDialog.getByLabel("Name").fill(`Smoke ${suffix}`);
  await serverDialog.getByRole("button", { name: "Erstellen" }).click();
  // A new server opens on its overview, with an invite link already made.
  await a.page.waitForURL(/\/s\/[^/]+$/);
  const inviteDialog = a.page.getByRole("dialog", { name: /einladen$/ });
  await a.page.waitForFunction(() =>
    document
      .querySelector('input[aria-label="Einladungslink"]')
      ?.value.includes("/invite/"),
  );
  const invite = await inviteDialog
    .getByRole("textbox", { name: "Einladungslink" })
    .inputValue();
  // Closing the dialog revokes a link nobody copied or shared
  // (inviteSession.ts), so take it the way a user would first.
  await inviteDialog.getByRole("button", { name: "Link kopieren" }).click();
  await inviteDialog.getByRole("button", { name: "Schließen" }).click();
  await a.page
    .getByRole("link", { name: /allgemein/ })
    .first()
    .click();
  await a.page.waitForURL(/\/s\/[^/]+\/c\//);
  const textUrl = a.page.url();
  await a.page.locator("summary.server-sidebar-menu-button").click();
  await a.page.getByRole("button", { name: "Kanal erstellen" }).click();
  const channelDialog = a.page.getByRole("dialog", { name: "Kanal erstellen" });
  await channelDialog.getByText("Sprache", { exact: true }).click();
  await channelDialog.getByLabel("Name").fill("Smoke Voice");
  await channelDialog.getByRole("button", { name: "Erstellen" }).click();
  await a.page.getByRole("link", { name: "Smoke Voice" }).click();
  const voiceUrl = a.page.url();

  const b = await participant("Smoke B");
  await b.page.goto(invite);
  await b.page.getByRole("button", { name: "Beitreten" }).click();
  await b.page.waitForURL(/\/s\//);
  await b.page.goto(voiceUrl);

  await a.page
    .locator(".voice-room")
    .getByRole("button", { name: "Beitreten", exact: true })
    .click();
  await b.page
    .locator(".voice-room")
    .getByRole("button", { name: "Beitreten", exact: true })
    .click();
  // The camera and Live profiles are in Settings → Video (#570); the call
  // goes on meanwhile.
  await a.page
    .locator(".user-panel")
    .getByRole("link", { name: "Einstellungen", exact: true })
    .click();
  await a.page
    .getByRole("navigation", { name: "Einstellungsbereiche" })
    .getByRole("link", { name: "Video", exact: true })
    .click();
  const settings = a.page.locator(".settings-area--video");
  await settings
    .locator("#camera-stream-profile-resolution")
    .selectOption("480");
  await settings.locator("#camera-stream-profile-fps").selectOption("15");
  await settings
    .locator("#screen-stream-profile-resolution")
    .selectOption("2160");
  await settings.locator("#screen-stream-profile-fps").selectOption("60");
  await settings.getByLabel("Ton mitsenden", { exact: true }).check();
  // Video is uncapped by default; camera and Live share a budget only under
  // an explicit limit (or the data saver). The sender check below needs it.
  await settings.getByLabel("Eigenes Limit", { exact: true }).check();
  await settings
    .getByLabel("Eigenes gemeinsames Video-Limit (Mbit/s)", { exact: true })
    .fill("4");
  // Back to the voice room, past the settings' two pages.
  await a.page.goBack();
  await a.page.goBack();

  await a.page
    .getByRole("button", { name: "Kamera", exact: true })
    .first()
    .click();
  await a.page
    .getByRole("dialog")
    .getByRole("button", { name: "Kamera einschalten", exact: true })
    .click();
  await remoteVideo(b.page, "Smoke A");
  await relaySelected(a.page);
  await relaySelected(b.page);
  await waitForAudio(a.page, { sent: 30, received: 30 });
  const beforeLoss = await waitForAudio(b.page, { sent: 30, received: 30 });

  const ports = [
    ...(await selectedSfuPorts(a.page)),
    ...(await selectedSfuPorts(b.page)),
  ];

  if (process.env.GELABBER_SMOKE_MEDIA_PID) {
    // Match real selected SFU ICE source ports. Redis authority and media/Gateway
    // signaling use TCP and must remain healthy during the media-loss test.
    const { result: duringLoss, dropped } = await withUdpLoss(
      mediaTc,
      ports,
      async () => {
        await pause(8_000);
        return waitForAudio(b.page, {
          sent: beforeLoss.sent + 100,
          received: beforeLoss.received + 100,
        });
      },
    );
    await waitForAudio(b.page, {
      sent: duringLoss.sent + 100,
      received: duringLoss.received + 100,
    });
    console.log(
      `TURN-relayed Opus audio flowed through 8% SFU UDP netem packet loss and recovered (${dropped} UDP packets dropped; receiver reported ${duringLoss.lost - beforeLoss.lost} lost packets).`,
    );
  } else {
    missing(
      "GELABBER_SMOKE_MEDIA_PID (the media container's PID) for the packet-loss part",
    );
  }

  // "Live gehen" in the call bar opens the Live menu where a Live can carry
  // sound.
  await a.page
    .getByRole("button", { name: "Live gehen", exact: true })
    .first()
    .click();
  await a.page
    .getByRole("menuitem", { name: "Live gehen", exact: true })
    .click();
  const liveTile = b.page
    .locator("figure")
    .filter({ has: b.page.locator(`figcaption.${LIVE}`) });
  await liveTile
    .getByRole("button", { name: "Zuschauen", exact: true })
    .click();
  await remoteVideo(b.page, LIVE);
  await b.page.waitForFunction(
    async () => {
      for (const pc of window.__smokePeers ?? []) {
        const report = await pc.getStats();
        if (
          [...report.values()].some(
            (stat) =>
              stat.type === "inbound-rtp" &&
              stat.kind === "audio" &&
              /:sa(?:[-:]|$)/.test(stat.trackIdentifier ?? "") &&
              stat.packetsReceived > 10,
          )
        )
          return true;
      }
      return false;
    },
    null,
    { timeout: 30_000 },
  );
  await a.page.waitForFunction(
    () => {
      const video =
        (window.__smokePeers ?? [])
          .at(-1)
          ?.getSenders()
          .filter((sender) => sender.track?.kind === "video") ?? [];
      if (video.length !== 2) return false;
      const limits = video.map((sender) =>
        sender
          .getParameters()
          .encodings.reduce(
            (sum, encoding) => sum + (encoding.maxBitrate ?? 0),
            0,
          ),
      );
      return (
        limits.every((limit) => limit > 0) &&
        limits.reduce((a, b) => a + b, 0) <= 4_000_000
      );
    },
    null,
    { timeout: 20_000 },
  );
  // The diagnostics close Settings → Audio.
  await a.page
    .locator(".user-panel")
    .getByRole("link", { name: "Einstellungen", exact: true })
    .click();
  await a.page
    .getByRole("navigation", { name: "Einstellungsbereiche" })
    .getByRole("link", { name: "Audio", exact: true })
    .click();
  await a.page
    .locator("#diagnostics")
    .getByRole("region", { name: "Sprachdiagnose" })
    .waitFor();
  await a.page.goBack();
  await a.page.goBack();
  console.log(
    "Two accounts, camera + Live with stereo source audio, explicit Watch, SFU media, relay ICE and shared sender budget passed.",
  );

  await a.page.goto(textUrl);
  await b.page.goto(textUrl);
  for (const [extension, type] of [
    ["jpg", "image/jpeg"],
    ["png", "image/png"],
    ["webp", "image/webp"],
  ]) {
    const filename = `smoke.${extension}`;
    const bytes = await readFile(
      new URL(`./fixtures/${filename}`, import.meta.url),
    );
    await a.page.locator('input[type="file"]').first().setInputFiles({
      name: filename,
      mimeType: type,
      buffer: bytes,
    });
    await a.page
      .locator("form textarea")
      .fill(`Browser upload ${extension} ${suffix}`);
    await a.page.getByRole("button", { name: "Senden" }).click();
    // A picture loads once in view (loading="lazy") and may re-mount after a
    // failed first try. With a thumbnail's srcset its width says nothing
    // (#574), so it has to decode; the bytes are compared below.
    const picture = b.page.locator(`img[alt="${filename}"]`).last();
    await picture.scrollIntoViewIfNeeded({ timeout: 30_000 });
    await b.page.waitForFunction(
      (name) =>
        [...document.images]
          .filter((image) => image.alt === name)
          .at(-1)
          ?.decode()
          .then(
            () => true,
            () => false,
          ),
      filename,
      { timeout: 30_000 },
    );
    // The original, not the `?size=400` thumbnail the page shows.
    const original = new URL(await picture.getAttribute("src"), base);
    original.searchParams.delete("size");
    const response = await b.page.request.get(original.href);
    assert.equal(response.status(), 200);
    assert.deepEqual(await response.body(), bytes);
  }
  console.log(
    "JPEG, PNG and WebP upload, second-account rendering and byte-exact download passed.",
  );
} catch (error) {
  await mkdir("/tmp/gelabber-smoke", { recursive: true });
  await Promise.allSettled(
    pages.map((page, index) =>
      page.screenshot({
        path: `/tmp/gelabber-smoke/browser-${index + 1}.png`,
        fullPage: true,
      }),
    ),
  );
  console.error(error);
  process.exitCode = 1;
} finally {
  await browser.close();
}
