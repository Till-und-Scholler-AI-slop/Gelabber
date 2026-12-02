import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { openCallSettings } from "../voice/callBar.ts";
import { useVoice } from "../voice/session.ts";
import { useMediaSettings } from "../voice/settings.ts";
import { useSilentMic } from "../voice/silentMic.ts";
import { IDLE_VOICE } from "../voice/voiceStore.ts";
import { VoiceControls } from "./VoiceControls.tsx";
import { SilentMicNotice } from "./VoiceSessionControls.tsx";

const settings = () => page.getByRole("dialog", { name: "Anrufeinstellungen" });
const arrow = (name: string) => page.getByRole("button", { name, exact: true });
const notice = () => page.getByRole("status");

/** The call bar's controls and its notice, as the dock holds them. */
function Bar() {
  const silent = useSilentMic((s) => s.silent);
  return (
    <section className="voice-session-dock">
      <VoiceControls />
      {silent ? <SilentMicNotice /> : null}
    </section>
  );
}

// GEL-169: devices, noise filter and volumes from the stage.
describe("the call settings from the call bar", () => {
  beforeEach(() => {
    useVoice.setState({
      ...IDLE_VOICE,
      status: "joined",
      serverId: "s",
      channelId: "c",
    });
    useMediaSettings.getState().patch({ processingMode: "enhanced" });
  });
  afterEach(() => {
    openCallSettings(null);
    useSilentMic.setState({ silent: false });
    useVoice.setState({ ...IDLE_VOICE });
    useMediaSettings.getState().patch({ processingMode: "enhanced" });
  });

  it("open from the microphone's arrow, on the microphone", async () => {
    await render(<Bar />);
    expect(settings().query()).toBeNull();
    await userEvent.click(arrow("Eingabe-Einstellungen"));
    await expect.element(settings()).toBeVisible();
    await expect
      .element(arrow("Eingabe-Einstellungen"))
      .toHaveAttribute("aria-expanded", "true");
    await expect
      .element(settings().getByRole("combobox", { name: "Mikrofon" }))
      .toHaveFocus();
    // Devices, the two volumes and how the microphone opens are all here.
    for (const name of ["Gespräche", "Live-Ton"])
      await expect
        .element(settings().getByRole("slider", { name }))
        .toBeVisible();
    await expect
      .element(
        settings().getByRole("radiogroup", { name: "Sprachübertragung" }),
      )
      .toBeVisible();

    // The noise filter with the modes of the settings, changed in place.
    const filter = settings().getByRole("combobox", { name: "Rauschfilter" });
    await expect.element(filter).toHaveValue("enhanced");
    expect(
      [...(filter.element() as HTMLSelectElement).options].map(
        (option) => option.text,
      ),
    ).toEqual([
      "Verbesserte Sprache: Standard",
      "Verbesserte Sprache: Stark",
      "Browserfilter",
      "Original / Musik",
    ]);
    await userEvent.selectOptions(filter, "Original / Musik");
    expect(useMediaSettings.getState().processingMode).toBe("original");

    // The same arrow closes them again.
    await userEvent.click(arrow("Eingabe-Einstellungen"));
    await expect
      .element(arrow("Eingabe-Einstellungen"))
      .toHaveAttribute("aria-expanded", "false");
  });

  it("open from the headset's arrow, on the output", async () => {
    await render(<Bar />);
    await userEvent.click(arrow("Ausgabe-Einstellungen"));
    await expect.element(settings()).toBeVisible();
    await expect
      .element(arrow("Ausgabe-Einstellungen"))
      .toHaveAttribute("aria-expanded", "true");
    // Chromium lets the page choose the speaker; where a browser does not,
    // focus starts on the volume of the calls.
    await expect
      .element(settings().getByRole("combobox", { name: "Lautsprecher" }))
      .toHaveFocus();
  });

  it("open on the microphone from the notice of a silent one, which can be put away", async () => {
    await render(<Bar />);
    expect(notice().query()).toBeNull();
    useSilentMic.setState({ silent: true });
    await expect
      .element(notice().getByText("Dein Mikrofon sendet keinen Ton."))
      .toBeVisible();
    await userEvent.click(
      notice().getByRole("button", { name: "Mikrofon wählen" }),
    );
    await expect.element(settings()).toBeVisible();
    await expect
      .element(settings().getByRole("combobox", { name: "Mikrofon" }))
      .toHaveFocus();
    await userEvent.keyboard("{Escape}");
    await userEvent.click(
      notice().getByRole("button", { name: "Hinweis schließen" }),
    );
    expect(notice().query()).toBeNull();
  });

  it("do not open by themselves in the next call", async () => {
    const first = await render(<Bar />);
    await userEvent.click(arrow("Eingabe-Einstellungen"));
    await expect.element(settings()).toBeVisible();
    await first.unmount();
    await render(<Bar />);
    await expect
      .element(arrow("Eingabe-Einstellungen"))
      .toHaveAttribute("aria-expanded", "false");
    expect(settings().query()).toBeNull();
  });
});
