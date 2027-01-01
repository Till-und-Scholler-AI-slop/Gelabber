/* global console, performance, process */
// The script checks CI's web-checks job runs: the E2E harness checks, and the
// browser smokes that need only Playwright's Chromium (they answer /api and
// the gateway themselves). Every check runs; the exit code is nonzero if any
// failed. The app is built once, into GELABBER_WEB_DIST, for the smokes that
// serve it as it ships; an already set GELABBER_WEB_DIST is used as it is.
// The smokes run side by side on half the cores, the harness checks on the
// other half. Each check's output is printed once it ends, and one that runs
// past its time is killed and counted as failed.
import { mkdtemp, rm } from "node:fs/promises";
import { availableParallelism, tmpdir } from "node:os";
import { join } from "node:path";
import { buildApp } from "./built-app.mjs";
import { runWithin } from "./run-within.mjs";

const LIMIT_S = 240;

const vm = "--experimental-vm-modules";
// Longest first, so the slowest ones do not start last.
const checks = [
  [vm, "scripts/e2e/native-finish.checks.mjs"],
  ["scripts/e2e/held-renderer.checks.mjs"],
  ["scripts/e2e/faults.checks.mjs"],
  ["scripts/e2e/receive-loss.checks.mjs"],
  ["scripts/e2e/harness.checks.mjs"],
  ["scripts/e2e/rendered-frames.checks.mjs"],
  ["scripts/e2e/media-probe.checks.mjs"],
  ["scripts/e2e/publisher-encoders.checks.mjs"],
  ["scripts/e2e/receive-loss-proxy.checks.mjs"],
  ["scripts/e2e/browser-options.checks.mjs"],
  ["scripts/e2e/native-evaluate.checks.mjs"],
  ["scripts/e2e/page-evidence.checks.mjs"],
  [vm, "scripts/e2e/access-native.checks.mjs"],
  [vm, "scripts/e2e/media-extra.checks.mjs"],
  ["scripts/smoke-netem.checks.mjs"],
  ["scripts/prerequisite.checks.mjs"],
  [vm, "scripts/e2e/teardown.checks.mjs"],
  [vm, "scripts/e2e/media-runtime.checks.mjs"],
  [vm, "scripts/e2e/ci-fault-prepare.checks.mjs"],
  ["scripts/e2e/expected-failures.checks.mjs"],
  ["scripts/load/load.checks.mjs"],
  ["scripts/audio/benchmark-rnnoise.mjs"],
  ["scripts/run-within.checks.mjs"],
  ["scripts/accounted.checks.mjs"],
  ["scripts/compress-assets.checks.mjs"],
  ["scripts/release-differences.checks.mjs"],
];
// The same for the smokes.
const smokes = [
  ["scripts/smoke-chat-scroll.mjs"],
  ["scripts/smoke-phone-layout.mjs"],
  ["scripts/smoke-lazy-parts.mjs"],
  ["scripts/smoke-member-list.mjs"],
  ["scripts/smoke-boot-splash.mjs"],
];

const failed = [];
async function run(args) {
  const start = performance.now();
  const result = await runWithin(args, { limitMs: LIMIT_S * 1000 });
  const took = ((performance.now() - start) / 1000).toFixed(1);
  console.log(
    `--- node ${args.join(" ")}${result.killed ? `: killed after ${LIMIT_S} s` : ` (${took} s)`}`,
  );
  process.stdout.write(result.output);
  if (result.killed || result.code !== 0) failed.push(`node ${args.join(" ")}`);
}
async function inLanes(lanes, list) {
  const queue = [...list];
  await Promise.all(
    Array.from({ length: Math.min(lanes, queue.length) }, async () => {
      while (queue.length) await run(queue.shift());
    }),
  );
}

let built;
if (!process.env.GELABBER_WEB_DIST) {
  built = await mkdtemp(join(tmpdir(), "gelabber-checks-"));
  process.env.GELABBER_WEB_DIST = built;
}
try {
  // A failed build fails the run; the smokes then fail on the missing app.
  const building = built
    ? buildApp(built).catch((error) => {
        console.log(`--- vite build\n${error.stack ?? error}`);
        failed.push("vite build");
      })
    : undefined;
  // The smokes on half the cores once the app is built, the checks on the
  // rest from the start.
  const half = Math.max(1, Math.floor(availableParallelism() / 2));
  await Promise.all([
    inLanes(Math.max(1, availableParallelism() - half), checks),
    Promise.resolve(building).then(() => inLanes(half, smokes)),
  ]);
} finally {
  if (built) await rm(built, { recursive: true, force: true });
}

for (const name of failed) console.error(`Failed: ${name}`);
process.exit(failed.length ? 1 : 0);
