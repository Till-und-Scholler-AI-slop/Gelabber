import { playwright } from "@vitest/browser-playwright";
import { configDefaults, defineConfig } from "vitest/config";

// `*.browser.test.tsx` mounts components in Chromium and drives them with
// real focus, keys, clicks and layout; everything else runs in node.
const BROWSER_TESTS = "src/**/*.browser.test.tsx";

// The node project, also the one Stryker runs (vitest.mutation.config.ts).
export const NODE_TESTS = {
  name: "node",
  environment: "node" as const,
  exclude: [...configDefaults.exclude, BROWSER_TESTS],
};

export default defineConfig({
  test: {
    projects: [
      { extends: true, test: NODE_TESTS },
      {
        extends: true,
        // Vite finds these two only while the browser tests already run
        // (main.tsx and the gateway import them, no test file does), bundles
        // them then and reloads the page; a test file that is starting at
        // that moment never becomes ready (GEL-506).
        optimizeDeps: {
          include: ["react-dom/client", "zustand/react/shallow"],
        },
        test: {
          name: "browser",
          include: [BROWSER_TESTS],
          // After the node tests, so Chromium takes no CPU from their timers.
          sequence: { groupOrder: 1 },
          browser: {
            enabled: true,
            headless: true,
            provider: playwright(),
            // Desktop width: under 640px menus become bottom sheets.
            viewport: { width: 1280, height: 800 },
            instances: [{ browser: "chromium" }],
            screenshotFailures: false,
          },
        },
      },
    ],
  },
});
