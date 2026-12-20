// Runs in every `*.browser.test.tsx` before its tests.
import { beforeAll } from "vitest";
import { commands } from "vitest/browser";

declare module "vitest/browser" {
  interface BrowserCommands {
    /** Ends once Playwright knows the frame of this test file, by its URL. */
    testFrameKnown: (url: string) => Promise<void>;
  }
}

beforeAll(() => commands.testFrameKnown(location.href));
