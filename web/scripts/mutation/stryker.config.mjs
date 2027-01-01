import process from "node:process";

// Mutation testing of the web client (GEL-388), run by
// .github/workflows/mutation-web.yml on the lines changed since the latest
// release. Stryker lives in this folder so that `npm ci` in web/ does not
// install it; run it from web/, where the paths below start. By hand, name
// what to mutate, or it mutates all of src/:
//   (cd scripts/mutation && npm ci)
//   scripts/mutation/node_modules/.bin/stryker run scripts/mutation/stryker.config.mjs \
//     --mutate src/messages/markdown.ts:10-40 --concurrency 2

// Stryker runs the tests in threads. There `vi.stubEnv("TZ", …)` does not move
// the clock, so the tests that stub this zone get it from the process.
process.env.TZ = "Europe/Berlin";

/** @type {import('@stryker-mutator/api/core').PartialStrykerOptions} */
export default {
  testRunner: "vitest",
  vitest: { configFile: "vitest.mutation.config.ts" },
  coverageAnalysis: "perTest",
  // Vitest checks no types, and the comment Stryker would add against type
  // errors changes pages whose exact text a test checks (public/offline.html).
  disableTypeChecks: false,
  // Stryker rewrites the tsconfig with ts.parseConfigFileTextToJson, which
  // TypeScript 7 no longer has; ours needs no rewrite, so it gets no file.
  tsconfigFile: "tsconfig.stryker-none.json",
  // The workflow mutates only changed lines; it keeps no state between runs.
  incremental: false,
  // Changed lines that no node test imports are reported, not an error.
  allowEmpty: true,
  reporters: ["json", "html", "progress-append-only"],
};
