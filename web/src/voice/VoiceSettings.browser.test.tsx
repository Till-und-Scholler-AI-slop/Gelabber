import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useMediaSettings } from "./settings.ts";
import { MediaSettingsForm } from "./VoiceSettings.tsx";

const field = () =>
  page.getByRole("spinbutton", {
    name: "Eigenes gemeinsames Video-Limit (Mbit/s)",
  });
const error = () => page.getByRole("alert");
const RANGE =
  "Erlaubt sind 0,001 bis 4294,967 Mbit/s. Bis dahin gilt weiter 10 Mbit/s.";
const stored = () => useMediaSettings.getState().videoUploadLimit;

// GEL-109: a value the field does not accept said nothing and silently
// kept the old limit.
describe("custom video upload limit", () => {
  beforeEach(() => {
    useMediaSettings.getState().patch({ videoUploadLimit: 10_000_000 });
  });
  afterEach(() => {
    useMediaSettings.getState().patch({ videoUploadLimit: 0 });
  });

  it("says which values it accepts once the field is left, and keeps the stored limit", async () => {
    await render(<MediaSettingsForm section="video" />);
    await expect.element(field()).toHaveValue(10);

    // Typing "0" on the way to "0.5" is no error yet.
    await userEvent.fill(field(), "0");
    expect(error().query()).toBeNull();

    for (const text of ["", "0", "0.0005", "5000"]) {
      await userEvent.fill(field(), text);
      await userEvent.tab();
      await expect.element(error()).toHaveTextContent(RANGE);
      await expect.element(field()).toHaveAttribute("aria-invalid", "true");
      expect(stored()).toBe(10_000_000);
    }

    await userEvent.fill(field(), "2.5");
    await expect.element(field()).not.toHaveAttribute("aria-invalid");
    expect(error().query()).toBeNull();
    expect(stored()).toBe(2_500_000);
  });

  it("checks the value on Enter too", async () => {
    await render(<MediaSettingsForm section="video" />);
    await userEvent.fill(field(), "");
    await userEvent.keyboard("{Enter}");
    await expect.element(error()).toHaveTextContent(RANGE);
    expect(stored()).toBe(10_000_000);
  });
});
