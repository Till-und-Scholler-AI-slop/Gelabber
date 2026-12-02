import { describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import type {
  ComparisonState,
  MicrophoneLevels,
} from "./microphoneComparison.ts";

type Callbacks = {
  state: (state: ComparisonState) => void;
  levels: (levels: MicrophoneLevels) => void;
};

// The test's capture is the page's to give: what it measures comes from here.
const test = vi.hoisted(() => ({ callbacks: null as Callbacks | null }));
vi.mock("./microphoneComparison.ts", () => ({
  createMicrophoneComparison: (_settings: unknown, callbacks: Callbacks) => {
    test.callbacks = callbacks;
    return {
      start: () => {
        callbacks.state({
          phase: "active",
          message: "Lokale Rauschunterdrückung aktiv",
        });
        return Promise.resolve();
      },
      stop: () => {},
      record: () => {},
      endRecording: () => {},
      clearClips: () => {},
    };
  },
}));

const { MicrophoneTest } = await import("./MicrophoneTest.tsx");

const SILENT =
  "Dein Mikrofon sendet keinen Ton. Prüfe das Gerät oder wähle ein anderes.";
const levels = (silent: boolean): MicrophoneLevels => ({
  before: 0,
  after: 0,
  clipping: false,
  silent,
});

// GEL-169: the microphone test says what the call bar says.
describe("the microphone test", () => {
  it("says that the microphone sends no sound, until it does", async () => {
    await render(<MicrophoneTest onClose={() => {}} />);
    await userEvent.click(page.getByRole("button", { name: "Test starten" }));
    await expect
      .element(page.getByText("Lokale Rauschunterdrückung aktiv"))
      .toBeVisible();
    expect(page.getByText(SILENT).query()).toBeNull();

    test.callbacks!.levels(levels(true));
    await expect.element(page.getByText(SILENT)).toBeVisible();

    test.callbacks!.levels(levels(false));
    await expect
      .element(page.getByText("Lokale Rauschunterdrückung aktiv"))
      .toBeVisible();
    expect(page.getByText(SILENT).query()).toBeNull();
  });
});
