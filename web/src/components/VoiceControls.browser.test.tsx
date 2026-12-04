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
import { CallAnnouncement, SilentMicNotice } from "./VoiceSessionControls.tsx";

const input = () => page.getByRole("dialog", { name: "Eingabe-Einstellungen" });
const output = () =>
  page.getByRole("dialog", { name: "Ausgabe-Einstellungen" });
const arrow = (name: string) => page.getByRole("button", { name, exact: true });
const notice = () => page.getByRole("status");

/** The call bar's controls and its notice, as the dock holds them. */
function Bar() {
  const silent = useSilentMic((s) => s.silent && !s.dismissed);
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
    useSilentMic.setState({ silent: false, dismissed: false });
    useVoice.setState({ ...IDLE_VOICE });
    useMediaSettings.getState().patch({ processingMode: "enhanced" });
  });

  // Design review F11-F13: each arrow opens what belongs to its button.
  it("open the microphone's settings from its arrow", async () => {
    await render(<Bar />);
    expect(input().query()).toBeNull();
    await userEvent.click(arrow("Eingabe-Einstellungen"));
    await expect.element(input()).toBeVisible();
    await expect
      .element(arrow("Eingabe-Einstellungen"))
      .toHaveAttribute("aria-expanded", "true");
    await expect
      .element(input().getByRole("combobox", { name: "Mikrofon" }))
      .toHaveFocus();
    // The level the others hear, under its own caption.
    await expect
      .element(
        input().getByRole("meter", { name: "Pegel, den die anderen hören" }),
      )
      .toBeVisible();
    await expect
      .element(input().getByText("Pegel, den die anderen hören"))
      .toBeVisible();
    // The gain, changed in place.
    const gain = input().getByRole("slider", { name: "Mikrofonverstärkung" });
    await expect.element(gain).toHaveValue("100");
    await userEvent.fill(gain, "150");
    expect(useMediaSettings.getState().inputGain).toBe(1.5);
    // How the microphone opens, by its visible name.
    await expect
      .element(input().getByRole("radiogroup", { name: "Sprachübertragung" }))
      .toBeVisible();
    await expect
      .element(input().getByText("Sprachübertragung", { exact: true }))
      .toBeVisible();
    // No volumes and no camera here: they are the headset's and the page's.
    for (const name of ["Gespräche", "Live-Ton"])
      expect(input().getByRole("slider", { name }).query()).toBeNull();
    expect(
      input().getByRole("combobox", { name: "Kamera" }).query(),
    ).toBeNull();

    // The noise filter with the modes of the settings, changed in place.
    const filter = input().getByRole("combobox", { name: "Rauschfilter" });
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

  it("test the microphone from its settings", async () => {
    await render(<Bar />);
    await userEvent.click(arrow("Eingabe-Einstellungen"));
    await userEvent.click(
      input().getByRole("button", { name: "Mikrofon testen und vergleichen" }),
    );
    await expect
      .element(page.getByRole("dialog", { name: "Mikrofon testen" }))
      .toBeVisible();
    expect(input().query()).toBeNull();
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
    const filter = input().getByRole("combobox", { name: "Rauschfilter" });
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

  it("open the speaker and the volumes from the headset's arrow", async () => {
    await render(<Bar />);
    await userEvent.click(arrow("Ausgabe-Einstellungen"));
    await expect.element(output()).toBeVisible();
    await expect
      .element(arrow("Ausgabe-Einstellungen"))
      .toHaveAttribute("aria-expanded", "true");
    // Chromium lets the page choose the speaker; where a browser does not,
    // focus starts on the volume of the calls.
    await expect
      .element(output().getByRole("combobox", { name: "Lautsprecher" }))
      .toHaveFocus();
    for (const name of ["Gespräche", "Live-Ton"])
      await expect
        .element(output().getByRole("slider", { name }))
        .toBeEnabled();
    expect(
      output().getByRole("combobox", { name: "Mikrofon" }).query(),
    ).toBeNull();
    // Design review F20: the same volumes as the bar's other popovers,
    // which deafening switches off.
    useVoice.setState({ deafened: true, muted: true });
    for (const name of ["Gespräche", "Live-Ton"])
      await expect
        .element(output().getByRole("slider", { name }))
        .toBeDisabled();
    await expect.element(output().getByText("Taubgeschaltet.")).toBeVisible();
  });

  it("open on the microphone from the notice of a silent one, which can be put away", async () => {
    await render(<Bar />);
    expect(notice().query()).toBeNull();
    useSilentMic.setState({ silent: true });
    await expect
      .element(
        notice().getByText(
          "Niemand hört dich: Dein Mikrofon sendet keinen Ton. Prüfe den Stummschalter am Headset oder wähle ein anderes.",
        ),
      )
      .toBeVisible();
    // Design review F3: the microphone carries the mark as well.
    await expect
      .element(page.getByRole("button", { name: "Stummschalten" }))
      .toHaveAccessibleDescription("Dein Mikrofon sendet keinen Ton");
    await userEvent.click(
      notice().getByRole("button", { name: "Mikrofon wählen" }),
    );
    await expect.element(input()).toBeVisible();
    await expect
      .element(input().getByRole("combobox", { name: "Mikrofon" }))
      .toHaveFocus();
    // Design review F2: the settings say which device sends nothing.
    await expect
      .element(input().getByRole("combobox", { name: "Mikrofon" }))
      .toHaveAccessibleDescription("Kein Signal von diesem Gerät.");
    await userEvent.keyboard("{Escape}");
    await userEvent.click(
      notice().getByRole("button", { name: "Hinweis schließen" }),
    );
    expect(notice().query()).toBeNull();
    // Put away, the words go; the mark stays until a signal comes.
    await expect
      .element(page.getByRole("button", { name: "Stummschalten" }))
      .toHaveAccessibleDescription("Dein Mikrofon sendet keinen Ton");
  });

  // Design review F25: a status inserted with its words is often not read
  // out; the region that is always there says them.
  it("say a silent microphone to a screen reader as it comes", async () => {
    function Announcer() {
      const voice = useVoice();
      const silent = useSilentMic((s) => s.silent && !s.dismissed);
      return <CallAnnouncement voice={voice} micSilent={silent} />;
    }
    await render(<Announcer />);
    const region = page.getByRole("status");
    expect(region.element().textContent).toBe("");
    useSilentMic.setState({ silent: true });
    await expect
      .element(region)
      .toHaveTextContent(
        "Niemand hört dich: Dein Mikrofon sendet keinen Ton. Prüfe den Stummschalter am Headset oder wähle ein anderes.",
      );
  });

  it("do not open by themselves in the next call", async () => {
    const first = await render(<Bar />);
    await userEvent.click(arrow("Eingabe-Einstellungen"));
    await expect.element(input()).toBeVisible();
    await first.unmount();
    await render(<Bar />);
    await expect
      .element(arrow("Eingabe-Einstellungen"))
      .toHaveAttribute("aria-expanded", "false");
    expect(input().query()).toBeNull();
  });
});
