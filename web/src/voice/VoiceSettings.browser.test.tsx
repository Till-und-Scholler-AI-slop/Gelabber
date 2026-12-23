import type { ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

// The audio section links to the notification settings.
vi.mock("@tanstack/react-router", async (original) => ({
  ...(await original<typeof import("@tanstack/react-router")>()),
  Link: ({ children }: { children: ReactNode }) => <a>{children}</a>,
}));

import {
  resetMediaSettingsForTests,
  useMediaSettings,
  videoSendBudget,
} from "./settings.ts";
import { useInstallation } from "../pwa/install.ts";
import { MediaSettingsForm } from "./VoiceSettings.tsx";

const field = () =>
  page.getByRole("spinbutton", {
    name: "Eigenes gemeinsames Video-Limit (Mbit/s)",
  });
const error = () => page.getByRole("alert");
const RANGE =
  "Erlaubt sind 0,5 bis 100 Mbit/s. Bis dahin gilt weiter 10 Mbit/s.";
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

    for (const text of ["", "0", "0.4", "101"]) {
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

  it("says nothing while typing again after the field was left", async () => {
    await render(<MediaSettingsForm section="video" />);
    await userEvent.fill(field(), "0.4");
    await userEvent.tab();
    await expect.element(error()).toHaveTextContent(RANGE);
    await userEvent.fill(field(), "2.5");
    await userEvent.tab();
    await expect.element(field()).not.toHaveAttribute("aria-invalid");

    // Back in the field, "0" on the way to "0.5" is no error yet.
    await userEvent.click(field());
    await userEvent.fill(field(), "0");
    await expect.element(field()).toHaveValue(0);
    expect(error().query()).toBeNull();
    await expect.element(field()).not.toHaveAttribute("aria-invalid");
    expect(stored()).toBe(2_500_000);
  });

  // Only new values must fall in the range: a limit stored before it keeps
  // applying, and the field showing it is no error.
  for (const [limit, shown] of [
    [200_000_000, 200],
    [200_000, 0.2],
  ] as const)
    it(`keeps a stored limit of ${shown} Mbit/s outside the range`, async () => {
      useMediaSettings.getState().patch({ videoUploadLimit: limit });
      await render(<MediaSettingsForm section="video" />);
      await expect.element(field()).toHaveValue(shown);
      await userEvent.click(field());
      await userEvent.tab();
      await expect.element(field()).not.toHaveFocus();
      expect(error().query()).toBeNull();
      await expect.element(field()).not.toHaveAttribute("aria-invalid");
      expect(stored()).toBe(limit);
      expect(videoSendBudget(useMediaSettings.getState())).toBe(limit);
    });

  it("checks the value on Enter too", async () => {
    await render(<MediaSettingsForm section="video" />);
    await userEvent.fill(field(), "");
    await userEvent.keyboard("{Enter}");
    await expect.element(error()).toHaveTextContent(RANGE);
    expect(stored()).toBe(10_000_000);
  });
});

describe("lowering the Lives while someone speaks (GEL-215)", () => {
  afterEach(resetMediaSettingsForTests);

  it("is off at first; switched on, its strength and the own voice can be chosen", async () => {
    await render(<MediaSettingsForm section="audio" />);
    const lower = page.getByRole("switch", {
      name: "Live-Ton absenken, wenn jemand spricht",
    });
    const own = page.getByRole("switch", {
      name: "Auch wenn du selbst sprichst",
    });
    const strong = page.getByRole("radio", { name: "Stark" });
    await expect.element(lower).not.toBeChecked();
    await expect.element(strong).toBeDisabled();
    await expect.element(own).toBeDisabled();

    await lower.click();
    await expect
      .element(page.getByRole("radio", { name: "Mittel" }))
      .toBeChecked();
    await expect.element(own).not.toBeChecked();
    await strong.click();
    await own.click();
    expect(useMediaSettings.getState()).toMatchObject({
      liveDucking: true,
      liveDuckingStrength: "strong",
      liveDuckingOwn: true,
    });
  });
});

describe("a phone whose browser cannot choose the speaker (GEL-350)", () => {
  const own = Object.getOwnPropertyDescriptor(
    HTMLMediaElement.prototype,
    "setSinkId",
  )!;
  afterEach(() => {
    Object.defineProperty(HTMLMediaElement.prototype, "setSinkId", own);
    useInstallation.setState(useInstallation.getInitialState(), true);
  });

  it("is told that the phone decides where the sound goes", async () => {
    Reflect.deleteProperty(HTMLMediaElement.prototype, "setSinkId");
    useInstallation.setState({ mobile: true });
    await render(<MediaSettingsForm section="audio" />);
    await expect
      .element(
        page.getByText("Wo der Ton herauskommt, entscheidet dein Handy."),
      )
      .toBeVisible();
    expect(
      page.getByRole("combobox", { name: "Lautsprecher" }).query(),
    ).toBeNull();
  });
});

describe("spatial audio (GEL-194)", () => {
  const spatial = () => page.getByRole("switch", { name: "Räumlicher Klang" });
  const reason = "Dieser Browser kann das nur über den Standardlautsprecher.";
  const own = Object.getOwnPropertyDescriptor(
    HTMLMediaElement.prototype,
    "setSinkId",
  )!;
  afterEach(() => {
    Object.defineProperty(HTMLMediaElement.prototype, "setSinkId", own);
    resetMediaSettingsForTests();
  });

  it("is off at first and kept on this device once switched on", async () => {
    await render(<MediaSettingsForm section="audio" />);
    await expect.element(spatial()).not.toBeChecked();
    await spatial().click();
    await expect.element(spatial()).toBeChecked();
    expect(useMediaSettings.getState().spatialAudio).toBe(true);
    expect(localStorage.getItem("gelabber.media")).toContain(
      '"spatialAudio":true',
    );
  });

  it("is disabled with a reason only while the browser cannot reach the chosen speaker", async () => {
    Reflect.deleteProperty(HTMLMediaElement.prototype, "setSinkId");
    await render(<MediaSettingsForm section="audio" />);
    await expect.element(spatial()).toBeEnabled();
    expect(page.getByText(reason).query()).toBeNull();

    useMediaSettings.getState().patch({ audioOutputId: "headset" });
    await expect.element(spatial()).toBeDisabled();
    await expect.element(page.getByText(reason)).toBeVisible();
  });
});

describe("watching new Lives automatically (GEL-222)", () => {
  afterEach(resetMediaSettingsForTests);

  it("is off until it is switched on", async () => {
    await render(<MediaSettingsForm section="video" />);
    const watch = page.getByRole("switch", {
      name: "Neue Lives automatisch ansehen",
    });
    await expect.element(watch).not.toBeChecked();
    await watch.click();
    await expect.element(watch).toBeChecked();
    expect(useMediaSettings.getState().autoWatchLives).toBe(true);
  });
});
