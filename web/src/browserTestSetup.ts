// Runs in every `*.browser.test.tsx` before its tests.
import { beforeAll } from "vitest";
import { commands } from "vitest/browser";

// Body is the `@container app` the layouts ask, as in the app.
import "./appContainer.css";

declare module "vitest/browser" {
  interface BrowserCommands {
    /** Ends once Playwright knows the frame of this test file, by its URL,
     * and the mouse is outside the window. */
    testFrameKnown: (url: string) => Promise<void>;
    /** Answers requests for these pictures (a path, or a whole URL) with a
     * GIF's bytes, or fails them (null), from now on; forgets earlier ones. */
    serveImages: (images: Record<string, number[] | null>) => Promise<void>;
    /** Every request for a served picture so far, in order. */
    servedImages: () => Promise<{ url: string; referer: string | null }[]>;
  }
}

// Before the test file and the stores it imports load: a page runs one file
// after another, and what one stored on the device is not the next one's.
localStorage.clear();
sessionStorage.clear();

beforeAll(() => commands.testFrameKnown(location.href));
