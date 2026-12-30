import { playwright } from "@vitest/browser-playwright";
import { configDefaults, defineConfig } from "vitest/config";
import type { Page } from "playwright";
import type { BrowserCommand } from "vitest/node";

// `*.browser.test.tsx` mounts components in Chromium and drives them with
// real focus, keys, clicks and layout; everything else runs in node.
const BROWSER_TESTS = "src/**/*.browser.test.tsx";

// The node project, also the one Stryker runs (vitest.mutation.config.ts).
export const NODE_TESTS = {
  name: "node",
  environment: "node" as const,
  exclude: [...configDefaults.exclude, BROWSER_TESTS],
};

// Vitest looks up the frame of a test file by its name, for a click or a key,
// and Playwright hears of a new frame, and that the last file's is gone, only
// a moment later. On a busy machine a file's first click came before that and
// failed: "Frame was detached", or `Cannot find "vitest-iframe"` (GEL-676;
// vitest-dev/vitest#11876 and #11928).
//
// The files of one page share its mouse too: it goes outside the window, or
// it would hover over whatever a file draws where the file before left it.
const testFrameKnown: BrowserCommand<[url: string]> = async ({ page }, url) => {
  await new Promise<void>((resolve) => {
    const check = () => {
      if (page.frame("vitest-iframe")?.url() !== url) return;
      page.off("framenavigated", check);
      page.off("framedetached", check);
      resolve();
    };
    page.on("framenavigated", check);
    page.on("framedetached", check);
    check();
  });
  await page.mouse.move(-1, -1);
};

// Pictures a test file serves (`serveImages`), by path or whole URL: a GIF's
// bytes, or null for a failed load. Every request for one is noted, with its
// Referer, for `servedImages`. Files run side by side, each with its own
// addresses.
type ImageRequest = { url: string; referer: string | null };
type Served = {
  images: Map<string, number[] | null>;
  requests: ImageRequest[];
};
// Node's, where this file runs; the project has no Node types.
declare const Buffer: { from(bytes: number[]): Uint8Array };
const servedByFile = new Map<string | undefined, Served>();
const routedPages = new WeakSet<Page>();
function servedImage(url: URL) {
  const path = `${url.pathname}${url.search}`;
  for (const served of servedByFile.values()) {
    for (const key of [url.href, path]) {
      if (served.images.has(key)) return { served, key };
    }
  }
  return null;
}
const serveImages: BrowserCommand<[Record<string, number[] | null>]> = async (
  { page, testPath },
  images,
) => {
  servedByFile.set(testPath, {
    images: new Map(Object.entries(images)),
    requests: [],
  });
  if (routedPages.has(page)) return;
  routedPages.add(page);
  await page.route(
    (url) => servedImage(url) !== null,
    async (route) => {
      const request = route.request();
      const found = servedImage(new URL(request.url()));
      if (!found) return route.continue();
      const referer = (await request.allHeaders())["referer"] ?? null;
      found.served.requests.push({ url: found.key, referer });
      const bytes = found.served.images.get(found.key);
      if (!bytes) return route.abort();
      return route.fulfill({
        contentType: "image/gif",
        body: Buffer.from(bytes),
      });
    },
  );
};
const servedImages: BrowserCommand<[]> = ({ testPath }) => [
  ...(servedByFile.get(testPath)?.requests ?? []),
];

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
          setupFiles: ["src/browserTestSetup.ts"],
          // `expect.element` waits as long as its test may run; a poll would
          // give up after a second, which a busy runner needs for one picture.
          expect: { poll: { timeout: 10_000 } },
          // After the node tests, so Chromium takes no CPU from their timers.
          sequence: { groupOrder: 1 },
          browser: {
            enabled: true,
            headless: true,
            provider: playwright(),
            commands: { testFrameKnown, serveImages, servedImages },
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
