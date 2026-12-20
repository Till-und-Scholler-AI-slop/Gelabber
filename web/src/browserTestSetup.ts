// Runs in every `*.browser.test.tsx` before its tests.
import { beforeAll } from "vitest";
import { commands } from "vitest/browser";

// Body is the `@container app` the layouts ask, as in the app.
import "./appContainer.css";

declare module "vitest/browser" {
  interface BrowserCommands {
    /** Ends once Playwright knows the frame of this test file, by its URL. */
    testFrameKnown: (url: string) => Promise<void>;
  }
}

beforeAll(() => commands.testFrameKnown(location.href));
