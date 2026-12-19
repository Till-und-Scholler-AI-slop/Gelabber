import { nativeEvaluate } from "./native-evaluate.mjs";
import { sampleVideoConsumers } from "./probe.mjs";
/* global window, document, innerWidth */
import {
  CheckFailure,
  check,
  click,
  liveTiles,
  navigate,
  openJoinAudio,
  snapshot,
  until,
  observe,
} from "./harness.mjs";

export const activePeers = (s) =>
  s.peers.filter((p) => p.connection !== "closed");
/** A member of a call holds at most one connection that sends (its
 * microphone, a Live) and one that only receives. */
export const oneSendOneReceive = (peers) =>
  peers.filter((p) => p.senders > 0).length <= 1 &&
  peers.filter((p) => !(p.senders > 0)).length <= 1;
export function armPlaybackRetry() {
  // Keep unmute/autoplay callbacks blocked until the real user click reaches
  // the retry button; lifting the fault earlier can remove that button.
  const release = (event) => {
    if (
      !event.isTrusted ||
      !["Wiedergabe starten", "Ton starten"].includes(
        event.target.closest?.("button")?.textContent?.trim(),
      )
    )
      return;
    window.__e2e.rejectPlayback = false;
    window.removeEventListener("click", release, true);
  };
  window.addEventListener("click", release, true);
}
export const decoded = (s) =>
  activePeers(s)
    .flatMap((p) => p.inbound)
    .filter((r) => r.kind === "video")
    .reduce((n, r) => n + (r.frames ?? 0), 0);
const encoded = (s) =>
  activePeers(s)
    .flatMap((p) => p.outbound)
    .filter((r) => r.kind === "video")
    .reduce((n, r) => n + (r.frames ?? 0), 0);
function sourceMatches(video, color) {
  return (
    video?.pixels &&
    video.pixels.source.every((v, i) => Math.abs(v - color[i]) < 45)
  );
}
/** Render assertions select their source through the real Watch action. A
 * Live (`s`) is watched inside its voice channel. With `publisher` (a
 * display name), only that person's Live, as a room may hold several. */
export async function watchSource(
  actor,
  kind,
  { deadlineEpochMs = Date.now() + 5_000, publisher } = {},
) {
  if (kind !== "live") return;
  const all = liveTiles(actor.page);
  const tiles = publisher
    ? all.filter({
        has: actor.page.locator(".voice-live-caption-name", {
          hasText: new RegExp(`^${publisher}$`),
        }),
      })
    : all;
  const start = tiles.getByRole("button", { name: "Zuschauen", exact: true });
  const stop = tiles.getByRole("button", {
    name: "Nicht mehr zuschauen",
    exact: true,
  });
  const controls = await until(
    async () => ({
      start: await start.count(),
      stop: await stop.count(),
      subscribed: await nativeEvaluate(
        actor,
        (sourceKind) =>
          window.__e2e.incomingTracks.some(
            (source) =>
              source.sourceKind === sourceKind &&
              source.track.readyState === "live" &&
              source.pc.connectionState === "connected" &&
              source.receiver.track === source.track &&
              source.pc.getReceivers().includes(source.receiver),
          ),
        "s",
      ),
    }),
    (state) =>
      (state.start === 1 && state.stop === 0) ||
      (state.start === 0 && (state.stop === 1 || state.subscribed)),
    "source-watch-control-not-ready",
    Math.max(0, deadlineEpochMs - Date.now()),
  );
  if (controls.start === 1)
    await start
      .first()
      .click({ timeout: Math.max(1, deadlineEpochMs - Date.now()) });
}
/** The video `progress` measures. Every Live in the room has a tile with a
 * video, an unwatched one paused and empty, and two Lives' tiles come in no
 * fixed order: with `publisher`, only that person's tile counts. */
export function measuredVideo(s, kind, publisher) {
  return s.videos.find(
    (v) => v.kind === kind && (!publisher || v.expectedPublisher === true),
  );
}
// The selected candidate pair of each connection that is not closed, with
// which connection it is (its index on the page), that connection's state,
// whether it sends, and whether it receives video.
export function selectedPaths(s) {
  return s.peers.flatMap((p, peer) =>
    p.connection === "closed"
      ? []
      : p.selected.map((pair) => ({
          peer,
          connection: p.connection,
          senders: p.senders,
          video: p.inbound.some((r) => r.kind === "video" && r.packets > 0),
          ...pair,
        })),
  );
}
// Every selected pair has succeeded, and goes through a relay exactly when
// the profile demands one.
export function pathsMatch(paths, relay) {
  return (
    paths.length > 0 &&
    paths.every(
      (p) =>
        p.state === "succeeded" &&
        (relay
          ? p.local === "relay"
          : p.local !== "relay" && p.remote !== "relay"),
    )
  );
}
// A selected pair can read `in-progress` in one getStats() while its
// connection carries the media: libwebrtc's state for "check has been sent,
// transaction is in progress" (p2p/base/connection_info.h). Whether a pair
// that succeeded goes back to it on a later check is not read here, so the
// path is waited for, not read once (GEL-465). A check on a path that
// carries media is answered within a round trip; 5 s, as long as the wait
// for changing frames before it, is no moment of re-checking.
export const SELECTED_PATH_MS = 5_000;
export async function waitForPath(read, relay, budget = SELECTED_PATH_MS) {
  try {
    return await until(
      async () => selectedPaths(await read()),
      (paths) => pathsMatch(paths, relay),
      "selected-network-path-mismatch",
      budget,
    );
  } catch (error) {
    if (
      error instanceof CheckFailure &&
      error.message === "selected-network-path-mismatch"
    )
      error.metrics = { paths: error.metrics.last };
    throw error;
  }
}
/** After the first frame (`first`, a snapshot), whether the snapshots so far
 * show more frames decoded and rendered, of the same source, whose pixels
 * changed: two of its frames read more than 80 apart. The fixture sweeps its
 * shade (probe.mjs); measured against the first frame alone, one in the
 * middle of the sweep needed another at its very end, and under the grain
 * of a larger screen the sweep reads only about 55 to 218, so a first frame
 * of about 135 to 138 could never pass (GEL-500). */
export function changingFrames(first, { kind, color, publisher }) {
  const initial = measuredVideo(first, kind, publisher);
  let low = initial.pixels.motion;
  let high = initial.pixels.motion;
  return (s) => {
    const video = measuredVideo(s, kind, publisher);
    if (!sourceMatches(video, color)) return false;
    low = low.map((v, i) => Math.min(v, video.pixels.motion[i]));
    high = high.map((v, i) => Math.max(v, video.pixels.motion[i]));
    return (
      decoded(s) > decoded(first) + 3 &&
      video.renderedFrames > initial.renderedFrames &&
      high.some((v, i) => v - low[i] > 80)
    );
  };
}
export async function progress(
  actor,
  {
    kind = "live",
    color = [220, 30, 30],
    budget = 5_000,
    relay = false,
    publisher,
    // Any simulcast layer of the 640×360 fixture (mediasoupConnection.ts).
    widths = [160, 320, 640],
  } = {},
) {
  const start = Date.now();
  const deadline = start + budget;
  if (publisher)
    await nativeEvaluate(
      actor,
      (name) => {
        window.__e2e.expectedLiveName = name;
      },
      publisher,
    );
  await watchSource(actor, kind, { deadlineEpochMs: deadline, publisher });
  const watchedAt = Date.now();
  const first = await until(
    () => snapshot(actor),
    (s) => {
      const video = measuredVideo(s, kind, publisher);
      return (
        decoded(s) > 0 &&
        widths.includes(video?.width) &&
        video.height === (video.width * 9) / 16 &&
        !video.paused &&
        sourceMatches(video, color)
      );
    },
    "decoded-correct-source-first-frame-deadline",
    Math.max(0, deadline - Date.now()),
  ).catch((error) => {
    // When the wait began and when the watcher had opted in (GEL-460).
    if (error instanceof CheckFailure)
      error.metrics = { ...error.metrics, startedAt: start, watchedAt };
    throw error;
  });
  const firstFrameMs = Date.now() - start;
  const last = await until(
    () => snapshot(actor),
    changingFrames(first, { kind, color, publisher }),
    "decoded-rendered-changing-frames-deadline",
    5_000,
  );
  await waitForPath(() => snapshot(actor), relay);
  return { firstFrameMs, startedAt: start, watchedAt, first, last };
}
// Every scenario starts with an open microphone and headset, whatever the
// one before it left for the next join (GEL-114).
async function reset(f) {
  for (const actor of [f.owner, f.member, f.watcher]) {
    await navigate(actor, f.voicePath, f.base);
    await openJoinAudio(actor);
  }
}
/** The publisher goes live and, with `watch`, the watcher watches.
 * `displaySize` is the size of the publisher's synthetic screen (probe.mjs). */
export async function begin(f, { displaySize, watch = true } = {}) {
  await reset(f);
  if (displaySize)
    await nativeEvaluate(
      f.owner,
      (size) => {
        window.__e2e.displaySize = size;
      },
      displaySize,
    );
  await click(f.owner, "Beitreten");
  await click(f.owner, "Live gehen");
  f.liveStartedAt = Date.now();
  await until(
    () => snapshot(f.owner),
    (s) => encoded(s) > 0,
    "publisher-encode-deadline",
  );
  if (watch) await click(f.watcher, "Zuschauen");
}
export async function interrupt(actor, plane) {
  check(["gateway", "media"].includes(plane), "unsupported-fault-plane");
  const count = await nativeEvaluate(
    actor,
    (plane) => {
      const sockets = window.__e2e.sockets.filter(
        (s) => s.plane === plane && s.ws.readyState === 1,
      );
      for (const s of sockets) s.ws.close(4000, "e2e-local-fault");
      return sockets.length;
    },
    plane,
  );
  check(count > 0, "fault-target-socket-missing");
  return count;
}
export async function mediaScenarios(h, f) {
  const budget = h.relay ? 10_000 : 5_000;
  const options = { relay: h.relay, budget };
  async function initialWatch() {
    await begin(f);
    const frames = await progress(f.watcher, options);
    // The watcher is in the call: a microphone, but no picture of its own.
    check(
      frames.last.cameraCalls === 0 && frames.last.displayCalls === 0,
      "watch-requested-capture",
      frames.last,
    );
    check(
      activePeers(frames.last).every((p) => p.senders <= 1),
      "watch-published-media",
      frames.last,
    );
    return frames;
  }
  let first = await h.run(
    "live-watch-in-room-default-autoplay",
    ["01", "08b"],
    initialWatch,
  );
  if (first.status === "NOT_RUN" && h.wants("late-watch-after-30s"))
    first = await h.setup(
      "late-watch-live-fixture",
      ["01", "08b"],
      initialWatch,
    );
  if (first.status === "PASS") {
    await h.run("late-watch-after-30s", ["01"], async () => {
      const baseline = await snapshot(f.owner);
      const late = await h.actor("LateWatch");
      // Closed however it ends, as the 20 cycles' late viewer.
      try {
        await f.join(late);
        // This is the specified late-join age, continuously checking encode/capture liveness.
        const start = f.liveStartedAt;
        while (Date.now() - start < 30_000) {
          await observe(
            Math.min(1_000, 30_000 - (Date.now() - start)),
            async () => {
              const s = await snapshot(f.owner);
              check(
                s.displayCalls === baseline.displayCalls &&
                  s.captures.some((c) => c.state === "live"),
                "late-join-publisher-restarted",
              );
              return s;
            },
          );
        }
        await click(late, "Zuschauen");
        const frames = await progress(late, options);
        const after = await snapshot(f.owner);
        check(
          after.displayCalls === baseline.displayCalls &&
            encoded(after) > encoded(baseline),
          "late-join-publisher-progress",
          after,
        );
        return { ageMs: Date.now() - start, ...frames, publisher: after };
      } finally {
        await late.context.close();
      }
    });
  } else h.blocked("late-watch-after-30s", "initial-live-watch-failed", ["01"]);
  for (const [id, plane] of [
    ["media-ws-capture-preserving-recovery", "media"],
    ["gateway-only-preserves-peer", "gateway"],
  ]) {
    await h.run(id, ["02", "05b"], async () => {
      await begin(f);
      await progress(f.watcher, options);
      const before = await snapshot(f.owner);
      await nativeEvaluate(f.owner, () => {
        window.__e2e.savedTrack = window.__e2e.captures.find(
          (c) => c.track.readyState === "live",
        ).track;
        window.__e2e.savedPeer = window.__e2e.peers.find(
          (p) => p.connectionState === "connected",
        );
      });
      const interruptedSockets = await interrupt(f.owner, plane);
      // Wait for a replacement signaling socket before measuring resumed frames.
      await until(
        () => snapshot(f.owner),
        (s) =>
          s.sockets.filter((x) => x.plane === plane && x.ready === 1).length >
          0,
        "signaling-reconnect-deadline",
        20_000,
      );
      const sample = () =>
        nativeEvaluate(f.owner, () => ({
          trackLive: window.__e2e.savedTrack?.readyState === "live",
          trackStillSent: window.__e2e.peers.some(
            (p) =>
              p.connectionState !== "closed" &&
              p.getSenders().some((s) => s.track === window.__e2e.savedTrack),
          ),
          originalPeerConnected:
            window.__e2e.savedPeer?.connectionState === "connected",
        }));
      // A new media socket comes first, its new transports after: wait until
      // a live peer sends the saved track again, or the track ended, then
      // compare. A client that never sends it again fails here.
      await until(
        sample,
        (state) => state.trackStillSent || !state.trackLive,
        "recovery-track-not-sent-again",
        20_000,
      );
      const after = await snapshot(f.owner);
      const identity = await sample();
      check(
        after.displayCalls === before.displayCalls &&
          identity.trackLive &&
          identity.trackStillSent,
        "recovery-recaptured-or-lost-track",
        { controlConfirmed: true, before, after, identity },
      );
      if (plane === "gateway")
        check(
          identity.originalPeerConnected &&
            after.peers.length === before.peers.length,
          "gateway-replaced-healthy-media",
          { controlConfirmed: true, before, after, identity },
        );
      const recovery = await progress(f.watcher, {
        ...options,
        budget: 20_000,
      });
      return { interruptedSockets, before, after, identity, recovery };
    });
  }
  await h.run("offline-8s-no-new-capture-gesture", ["02"], async () => {
    await begin(f);
    await progress(f.watcher, options);
    const before = await snapshot(f.owner);
    await f.owner.context.setOffline(true);
    try {
      await observe(8_000, () => snapshot(f.owner));
    } finally {
      await f.owner.context.setOffline(false);
    }
    const frames = await progress(f.watcher, { ...options, budget: 20_000 });
    const after = await snapshot(f.owner);
    check(
      after.displayCalls === before.displayCalls &&
        after.captures.filter((c) => c.state === "live").length === 1,
      "offline-capture-lost-or-reprompted",
      { before, after },
    );
    return {
      offlineMs: 8_000,
      before,
      after,
      frames,
      limitation:
        "browser offline can leave established UDP flowing; Media-WS fault is tested separately",
    };
  });
  await h.run(
    "watch-navigation-channel-binding-global-controls",
    ["08a"],
    async () => {
      await begin(f);
      await progress(f.watcher, options);
      // SPA navigation is crucial: page.goto would hide the bug by destroying the session.
      await f.watcher.page
        .getByRole("link", { name: "E2E Voice B", exact: true })
        .click();
      // Away from the call's page the watched Live goes on in the floating
      // view (GEL-147), beside the page. It shows only once the new page is
      // on screen, so its picture proves the navigation finished; the new
      // channel's stage must still hold no Live of the old one.
      const foreign = await until(
        () => snapshot(f.watcher),
        (s) => s.videos.some((v) => v.floating && v.width > 0),
        "watched-live-missing-from-floating-view",
      );
      check(
        !foreign.videos.some((v) => v.kind === "live" && !v.floating),
        "old-channel-live-rendered-under-new-channel",
        foreign,
      );
      // The watcher is in the call, so the call bar stays with it.
      const leave = f.watcher.page.getByRole("button", {
        name: "Verlassen",
        exact: true,
      });
      check((await leave.count()) > 0, "global-call-leave-unavailable", {
        controlConfirmed: true,
        watcherAfterNavigation: foreign,
      });
      await leave.first().click();
      await f.owner.page
        .getByRole("link", { name: "E2E Voice B", exact: true })
        .click();
      for (const name of ["Stummschalten", "Live gehen", "Verlassen"])
        check(
          (await f.owner.page
            .getByRole("button", { name, exact: true })
            .count()) > 0,
          "global-voice-control-unavailable",
        );
      await click(f.owner, "Stummschalten");
      await click(f.owner, "Live beenden");
      await click(f.owner, "Verlassen");
      return {
        watcherAfterNavigation: foreign,
        ownerAfterLeave: await snapshot(f.owner),
      };
    },
  );
  await h.run(
    "several-live-at-once-in-room",
    ["05b", "03b", "08b"],
    async () => {
      const { concurrentLive } = await import("./media-extra.mjs");
      return concurrentLive(h, f, { reset, options });
    },
  );
  await h.run(
    "20-live-start-stop-bounded-client-resources",
    ["01", "02", "05b"],
    async () => {
      await reset(f);
      await click(f.owner, "Beitreten");
      const cycles = [];
      for (let i = 0; i < 20; i++) {
        await click(f.owner, "Live gehen");
        await click(f.watcher, "Zuschauen");
        // A re-watch's first frame took up to 4.3 s on a loaded machine
        // (20 cycles, load 16 to 35), close to the 5 s budget; this scenario
        // claims bounded resources, not the first frame's time.
        const frames = await progress(f.watcher, {
          ...options,
          budget: options.budget * 3,
          color: i % 2 ? [30, 220, 30] : [220, 30, 30],
        });
        const beforeStopOwner = await snapshot(f.owner);
        const beforeStopInventory = await nativeEvaluate(
          f.watcher,
          sampleVideoConsumers,
          {
            publisher: f.owner.id,
            deadlineEpochMs: Date.now() + options.budget,
          },
        );
        check(
          beforeStopInventory.sources === 1 &&
            beforeStopInventory.selectedLiveSources === 1 &&
            beforeStopInventory.foreignSources === 0 &&
            beforeStopInventory.identitiesBound === 1 &&
            beforeStopInventory.sourceRtpRows === 1 &&
            beforeStopInventory.probatorRtpRows <= 1 &&
            beforeStopInventory.unexpectedRtpRows === 0 &&
            beforeStopInventory.invalidBindings === 0 &&
            // A watcher in the call sends its microphone too: one receive
            // and one send connection, as for every publisher.
            oneSendOneReceive(activePeers(frames.last)) &&
            activePeers(frames.last).every(
              (p) =>
                p.connection === "connected" &&
                p.transceivers <= 4 &&
                p.receivers <= 3 &&
                p.senders <= 1 &&
                p.localSdpBytes <= 32_000,
            ) &&
            activePeers(beforeStopOwner).length <= 2 &&
            activePeers(beforeStopOwner).every(
              (p) =>
                p.transceivers <= 4 &&
                p.senders <= 2 &&
                p.localSdpBytes <= 32_000,
            ),
          "active-cycle-client-resources-or-source-identity-invalid",
          {
            cycle: i + 1,
            owner: beforeStopOwner,
            watcher: frames.last,
            actualConsumerInventory: beforeStopInventory,
          },
        );
        // The watcher watches until the Live ends. The end takes the watch
        // along (GEL-454): the next cycle's Live asks with "Zuschauen" again.
        await click(f.owner, "Live beenden");
        await until(
          () => snapshot(f.owner),
          (s) => s.captures.every((c) => c.state === "ended"),
          "stopped-capture-still-live",
        );
        const owner = await snapshot(f.owner),
          watcher = await snapshot(f.watcher);
        cycles.push({
          cycle: i + 1,
          firstFrameMs: frames.firstFrameMs,
          owner,
          watcher,
          decodedFrames: decoded(frames.last),
          beforeStop: {
            owner: beforeStopOwner,
            watcher: frames.last,
            actualConsumerInventory: beforeStopInventory,
          },
        });
      }
      await click(f.owner, "Live gehen");
      const late = await h.actor("CycleWatch");
      // The late viewer joins the call to watch: it leaves with this
      // scenario, or the next ones hear a participant they did not expect.
      try {
        await f.join(late);
        await click(late, "Zuschauen");
        const last = await progress(late, options);
        const lateConsumers = await nativeEvaluate(late, sampleVideoConsumers, {
          publisher: f.owner.id,
          deadlineEpochMs: Date.now() + options.budget,
        });
        check(
          lateConsumers.sources === 1 &&
            lateConsumers.selectedLiveSources === 1 &&
            lateConsumers.foreignSources === 0 &&
            lateConsumers.identitiesBound === 1 &&
            lateConsumers.sourceRtpRows === 1 &&
            lateConsumers.probatorRtpRows <= 1 &&
            lateConsumers.unexpectedRtpRows === 0 &&
            lateConsumers.invalidBindings === 0,
          "late-watch-received-stale-publications",
          { last: last.last, actualConsumerInventory: lateConsumers },
        );
        check(
          cycles.every(
            (c) =>
              activePeers(c.owner).length <= 2 &&
              activePeers(c.owner).every(
                (p) =>
                  p.transceivers <= 4 &&
                  p.senders <= 1 &&
                  p.localSdpBytes <= 32_000,
              ),
          ),
          "publisher-resource-growth",
          { controlConfirmed: true, cycles, late: last },
        );
        check(
          cycles.every(
            (c) =>
              // Still in the call once the Live ended (see above).
              oneSendOneReceive(activePeers(c.watcher)) &&
              activePeers(c.watcher).every(
                (p) =>
                  p.transceivers <= 4 && p.receivers <= 2 && p.senders <= 1,
              ),
          ),
          "watch-resource-growth",
          { cycles, late: last },
        );
        return {
          cycles,
          late: last,
          actualConsumerInventory: lateConsumers,
          serverBounds: "BLOCKED: SFU task/publication counters not exposed",
        };
      } finally {
        await late.context.close();
      }
    },
  );
  await h.run(
    "cancelled-live-picker-keeps-voice-no-ghost",
    ["02", "05b"],
    async () => {
      await reset(f);
      await click(f.owner, "Beitreten");
      await nativeEvaluate(f.owner, () => {
        window.__e2e.cancelNextCapture = true;
      });
      await click(f.owner, "Live gehen");
      const result = await observe(2_000, () => snapshot(f.owner));
      check(
        result.captures.every((c) => c.state !== "live") &&
          (await f.owner.page
            .getByRole("button", {
              name: "Live gehen",
              exact: true,
              pressed: false,
            })
            .count()) > 0,
        "cancelled-picker-ghost-live",
        result,
      );
      check(
        (await f.owner.page
          .getByRole("button", { name: "Verlassen", exact: true })
          .count()) > 0,
        "cancelled-picker-lost-voice",
      );
      return result;
    },
  );
  await h.run("camera-live-source-identity", ["01", "08b"], async () => {
    await begin(f);
    await click(f.member, "Beitreten");
    await click(f.owner, "Kamera");
    await watchSource(f.member, "live");
    const live = await progress(f.member, options);
    const camera = await progress(f.member, {
      ...options,
      kind: "camera",
      color: [30, 60, 220],
    });
    return {
      live,
      camera,
      limitation: "arrival reorder not forced; natural native negotiation only",
    };
  });
  await h.run("autoplay-rejection-visible-click-retry", ["08a"], async () => {
    await reset(f);
    await click(f.owner, "Beitreten");
    await click(f.owner, "Live gehen");
    await nativeEvaluate(f.watcher, () => {
      window.__e2e.rejectPlayback = true;
    });
    await click(f.watcher, "Zuschauen");
    await until(
      () => snapshot(f.watcher),
      (s) => s.playRejected > 0,
      "blocked-play-fault-not-exercised",
    );
    const retry = f.watcher.page.getByRole("button", {
      name: /Wiedergabe starten|Ton starten|Abspielen|Wiedergabe wiederholen|Play/i,
    });
    await retry.first().waitFor({ state: "visible", timeout: 5_000 });
    check(
      (await retry.count()) > 0,
      "blocked-play-has-no-visible-retry",
      await snapshot(f.watcher),
    );
    await nativeEvaluate(f.watcher, armPlaybackRetry);
    await retry.first().click();
    return {
      fault:
        "synthetic NotAllowedError; normal browser policy tested separately",
      frames: await progress(f.watcher, options),
    };
  });
  const { mediaExtraScenarios } = await import("./media-extra.mjs");
  await h.run("active-call-responsive-controls", [], async () => {
    await reset(f);
    const page = f.owner.page;
    const originalViewport = page.viewportSize();
    const results = [];
    try {
      await page.setViewportSize({ width: 1487, height: 1058 });
      await click(f.owner, "Beitreten");
      await page.getByRole("region", { name: "Aktive Medien" }).waitFor();
      check(
        (await page
          .getByRole("button", { name: "Stummschalten", exact: true })
          .count()) === 1,
        "duplicate-in-room-call-controls",
      );
      await page
        .locator(`.channel-sidebar a[href="${f.textPath}"]`)
        .first()
        .click();
      await page.locator("textarea").waitFor();
      for (const viewport of [
        { width: 1487, height: 1058 },
        { width: 1366, height: 600 },
        { width: 390, height: 844 },
        { width: 780, height: 390 },
        { width: 844, height: 390 },
      ]) {
        await page.setViewportSize(viewport);
        const metrics = await until(
          () =>
            nativeEvaluate(f.owner, () => {
              const uncovered = (button) => {
                const bounds = button.getBoundingClientRect();
                const target = document.elementFromPoint(
                  bounds.x + bounds.width / 2,
                  bounds.y + bounds.height / 2,
                );
                return target === button || button.contains(target);
              };
              // Beside an empty field a narrow screen shows the microphone
              // in the place of "Senden" (GEL-309).
              const composerEnd = [
                ...document.querySelectorAll(
                  'button[aria-label="Senden"], .lr-voice-button',
                ),
              ].filter((button) => button.checkVisibility());
              // The call bar sits at the bottom at every width.
              const dock = document.querySelector(".voice-session-dock");
              const dockBounds = dock.getBoundingClientRect();
              const callControlsUncovered = [
                ...dock.querySelectorAll("button"),
              ].every(uncovered);
              return {
                composerUncovered:
                  composerEnd.length > 0 && composerEnd.every(uncovered),
                callControlsUncovered,
                dockAtBottom:
                  Math.abs(dockBounds.bottom - window.innerHeight) <= 1,
                overflow: document.documentElement.scrollWidth > innerWidth,
                channelsHeight: document
                  .querySelector(".sidebar-list-scroll")
                  .getBoundingClientRect().height,
              };
            }),
          (state) =>
            state.composerUncovered &&
            state.callControlsUncovered &&
            state.dockAtBottom &&
            !state.overflow,
          "call-dock-covers-chat-controls",
        );
        if (viewport.width <= 800) {
          await page
            .getByRole("button", { name: /^Navigation öffnen/ })
            .click();
        } else {
          // Measured on its own: the list settles after the resize.
          await until(
            () =>
              nativeEvaluate(f.owner, () => ({
                channelsHeight: document
                  .querySelector(".sidebar-list-scroll")
                  .getBoundingClientRect().height,
              })),
            (state) => state.channelsHeight >= 156,
            "channel-navigation-collapsed",
            2_000,
          );
        }
        // Scroll to the owner's controls, including on short landscape drawers.
        await page.locator("summary.server-sidebar-menu-button").click();
        await page
          .getByRole("button", { name: "Kanal erstellen", exact: true })
          .click();
        await page
          .getByRole("dialog", { name: "Kanal erstellen", exact: true })
          .waitFor();
        // The drawer makes way for a dialog opened from it; it closes before
        // the dialog opens and is drawn until its exit animation ends.
        if (viewport.width <= 800) {
          const navigation = page.getByRole("dialog", {
            name: "Navigation",
            exact: true,
          });
          await until(
            async () => ({ viewport, visible: await navigation.isVisible() }),
            (state) => !state.visible,
            "navigation-stacked-under-dialog",
            2_000,
          );
        }
        await page.keyboard.press("Escape");
        results.push({ viewport, ...metrics });
      }
      return { viewports: results };
    } finally {
      if (originalViewport) await page.setViewportSize(originalViewport);
    }
  });
  await mediaExtraScenarios(h, f, { reset, begin, options });
  h.blocked(
    "audible-voice-mute-deafen-quality",
    "requires two devices and human listening; existing relay audio smoke retained",
  );
  h.blocked(
    "sfu-publication-task-bounds",
    "no read-only per-test-room SFU counters",
    ["01"],
  );
  const { leaseFaultScenarios } = await import("./media-lease-faults.mjs");
  await leaseFaultScenarios(h, options);
  const { receiveLossScenario } = await import("./receive-loss.mjs");
  await receiveLossScenario(h, f, options);
  h.blocked(
    "packet-loss-audible-quality",
    "selected-UDP kernel harness reviewed; full remote netem and audible quality remain open",
  );
}
