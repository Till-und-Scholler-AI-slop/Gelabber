import { nativeEvaluate, NativeInterfaceFailure } from "./native-evaluate.mjs";
import { attemptAll } from "./teardown.mjs";
import {
  check,
  click,
  navigate,
  snapshot,
  until,
  observe,
} from "./harness.mjs";
import { progress } from "./media.mjs";
import {
  heldMedia,
  holdActiveMedia,
  releaseHeld,
  closeAccessActors,
} from "./access.mjs";
/* global window */
export async function closeLeaseFixture(h, f, restored) {
  const failures = await attemptAll([
    ...(!restored
      ? [
          ["api-resume", () => h.faultRuntime.resumeApi()],
          ["redis-restore", () => h.faultRuntime.redis.restore()],
        ]
      : []),
    [
      "held-restore-and-context-close",
      () => closeAccessActors([f.owner, f.member, f.watcher], [f.watcher]),
    ],
  ]);
  if (failures.length)
    throw new NativeInterfaceFailure({
      stage: "lease-owned-restore",
      failedSteps: failures,
      nativeDataAvailable: false,
    });
}
export async function leaseFaultScenarios(h, options) {
  const id = "api-redis-outage-live-lease-recovery";
  if (!h.faultRuntime?.media) {
    h.blocked(
      id,
      "requires owned API and approved SFU attached to own Redis proxy",
      ["05b", "03b", "08b"],
    );
    return;
  }
  await h.run(id, ["05b", "03b", "08b"], async () => {
    const controls = [];
    for (const plane of ["api", "redis"]) {
      const f = await h.fixture();
      const channel = f.voicePath.split("/").at(-1);
      let restored = false;
      try {
        await nativeEvaluate(
          f.member,
          (channel) => {
            window.__e2e.expectedVoiceChannel = channel;
          },
          channel,
        );
        await click(f.owner, "Beitreten");
        await click(f.owner, "Live gehen");
        await click(f.watcher, "Zuschauen");
        const initial = await progress(f.watcher, options);
        // "Zuschauen" from outside the call joins it (watchLive.ts), so
        // the room holds the publisher and the watcher.
        const before = await until(
          () => snapshot(f.member),
          (s) => s.liveOccupancy === 1 && s.voiceOccupancy === 2,
          "fixture-positive-passive-roster-missing",
        );
        const emptiedBefore = await nativeEvaluate(
          f.member,
          () => window.__e2e.voiceRosterEmptied,
        );
        await holdActiveMedia(f.watcher);
        const faultAt = Date.now();
        if (plane === "api") await h.faultRuntime.pauseApi();
        else h.faultRuntime.redis.block();
        const closed = await until(
          () => heldMedia(f.watcher),
          (s) => s.openSockets === 0,
          "authority-fault-did-not-close-native-media",
          plane === "api" ? 5_000 : 3_000,
        );
        const closeObservedMs = Date.now() - faultAt;
        //8s covers the existing5s seat/live TTL, without a Redis key mutation.
        const stopped = await observe(
          Math.max(0, 8_000 - (Date.now() - faultAt)),
          () => heldMedia(f.watcher),
        );
        const tail = await observe(1_000, () => heldMedia(f.watcher));
        check(
          tail.frames === stopped.frames,
          "authority-fault-kept-native-decoded-media",
          { controlConfirmed: true, plane, stopped, tail },
        );
        if (plane === "api") h.faultRuntime.resumeApi();
        else h.faultRuntime.redis.restore();
        restored = true;
        const restoredAt = Date.now();
        // The seats ran out during the outage. What the member must see
        // after it depends on the plane (GEL-421):
        // - API: the clients keep their gateway sockets, and the gateway
        //   renews the seats of the sockets it still holds. When that
        //   renewal runs before the first roster pass, the room is never
        //   empty in Redis and no roster frame needs to arrive. So this plane
        //   checks only that the member's roster agrees with the seats whose
        //   lease runs: consistency, not that a correction arrived.
        // - Redis: the security tick that cannot renew a seat ends the
        //   socket, so no seat outlives the outage without a fresh join, and
        //   the first roster pass after the restore drops the stale roster.
        //   The member must receive that empty roster, a frame counted as it
        //   arrives, not a state the poll has to catch, and then agree with
        //   the seats, which may again hold the clients that rejoined.
        const roster = await until(
          async () =>
            nativeEvaluate(
              f.member,
              (seats) => {
                const state = window.__e2e;
                const authority = new Map();
                for (const seat of seats)
                  authority.set(seat.u, authority.get(seat.u) || seat.live);
                const shown = new Map(
                  state.voiceRoster
                    .filter((entry) => entry.c === state.expectedVoiceChannel)
                    // `s`: publishes a screen (gateway VoiceEntry), i.e. is Live.
                    .map((entry) => [entry.u, entry.s === true]),
                );
                return {
                  matches:
                    shown.size === authority.size &&
                    [...authority].every(
                      ([user, live]) => shown.get(user) === live,
                    ),
                  voiceRosterSnapshots: state.voiceRosterSnapshots,
                  voiceRosterEmptied: state.voiceRosterEmptied,
                  voiceOccupancy: shown.size,
                  liveOccupancy: [...shown.values()].filter(Boolean).length,
                  authorityVoice: authority.size,
                  authorityLive: [...authority.values()].filter(Boolean).length,
                };
              },
              await h.faultRuntime.voiceSeats(channel),
            ),
          (s) =>
            s.matches &&
            (plane === "api" || s.voiceRosterEmptied > emptiedBefore),
          "passive-roster-not-corrected-after-authority-recovery",
          20_000,
        );
        await releaseHeld(f.watcher);
        // An explicit fresh voice join / Live start by B proves that a
        // different owner can go Live while A's old (Redis plane) or renewed
        // (API plane) claim exists; A's claim cannot block it.
        // A's own client may stay in the call or rejoin it and go Live again
        // after the outage (a room holds several Lives), so watch B's Live by
        // name.
        await click(f.member, "Beitreten");
        await click(f.member, "Live gehen");
        await navigate(f.watcher, f.voicePath, f.base);
        await click(f.watcher, "Beitreten");
        const resumed = await progress(f.watcher, {
          ...options,
          budget: 20_000,
          publisher: `E2E ${f.member.label}`,
        });
        await nativeEvaluate(
          f.watcher,
          (publisher) => {
            window.__e2e.expectedLivePublisher = publisher;
          },
          f.member.id,
        );
        const freshSource = await until(
          () => snapshot(f.watcher),
          (s) =>
            s.watchVideoSources.selectedLive === 1 &&
            s.watchVideoSources.foreign === 0,
          "fresh-live-selected-different-owner-not-confirmed",
        );
        controls.push({
          plane,
          initial,
          before,
          closeObservedMs,
          closed,
          stopped,
          tail,
          emptiedBefore,
          roster,
          recoveryMs: Date.now() - restoredAt,
          resumed,
          freshSource,
        });
      } finally {
        // These faults affect only captured own child/proxy references.
        await closeLeaseFixture(h, f, restored);
      }
    }
    return {
      controls,
      sourceBounds: {
        seatLiveTtlMs: 5_000,
        authorityIntervalMs: 1_000,
        redisDeadlineMs: 500,
      },
      limitation:
        "observed poll timestamps are not intrusive SFU task/publication metrics",
    };
  });
}
