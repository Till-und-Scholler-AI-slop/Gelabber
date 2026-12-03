import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import {
  noteAudioProcessing,
  useAudioProcessing,
} from "../voice/audioProcessing.ts";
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
    noteAudioProcessing(null);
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

  it("say under the noise filter what runs", async () => {
    const fellBack = "Starker Filter auf Standard umgestellt: Gerät zu langsam";
    useMediaSettings.getState().patch({ processingMode: "strong" });
    useAudioProcessing.setState({
      requested: "strong",
      actual: "strong",
      message: "Starke Rauschunterdrückung aktiv (DeepFilterNet3)",
    });
    await render(<Bar />);
    await userEvent.click(arrow("Eingabe-Einstellungen"));
    const filter = settings().getByRole("combobox", { name: "Rauschfilter" });
    // The line the select is described by, a status of its own.
    const status = () => {
      const id = filter.element().getAttribute("aria-describedby");
      const line = id ? document.getElementById(id) : null;
      return line?.getAttribute("role") === "status" ? line.textContent : null;
    };
    await expect.element(filter).toHaveValue("strong");
    // The chosen filter runs: what it costs.
    await expect
      .poll(status)
      .toBe(
        "Filtert auch Tippen und Klicken. Braucht mehr Rechenleistung, 10 ms mehr Verzögerung.",
      );

    // Strong fell back: the select still says Strong, the line why not.
    useAudioProcessing.setState({ actual: "enhanced", message: fellBack });
    await expect.poll(status).toBe(fellBack);
    await expect.element(filter).toHaveValue("strong");

    // Another choice: the capture is made again, which takes a moment.
    await userEvent.selectOptions(filter, "Browserfilter");
    await expect.poll(status).toBe("Wird geladen…");
    useAudioProcessing.setState({
      requested: "browser",
      actual: "browser",
      message: "Browserfilter aktiv",
    });
    await expect.poll(status).toBe("Der Rauschfilter deines Browsers.");

    // Without a capture there is nothing to say.
    noteAudioProcessing(null);
    await expect.poll(status).toBeNull();
    await expect.element(filter).toBeVisible();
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
