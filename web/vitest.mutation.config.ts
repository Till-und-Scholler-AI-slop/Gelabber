import { defineConfig } from "vitest/config";
import { NODE_TESTS } from "./vitest.config.ts";

// Stryker runs only the node tests (scripts/mutation/stryker.config.mjs, GEL-388).
// Its copy of the project ends at web/, so a test that reads the desktop app's
// files fails there (GEL-679).
const READS_OUTSIDE_WEB = "src/voice/backgroundAssets.test.mjs";

export default defineConfig({
  test: { ...NODE_TESTS, exclude: [...NODE_TESTS.exclude, READS_OUTSIDE_WEB] },
});
