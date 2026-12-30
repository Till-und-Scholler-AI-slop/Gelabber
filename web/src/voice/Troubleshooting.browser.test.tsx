import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { ConfirmHost } from "../components/ConfirmHost.tsx";
import { useVoiceDiagnostics, type DiagnosticSample } from "./diagnostics.ts";
import { resetMediaSettingsForTests, useMediaSettings } from "./settings.ts";
import { Troubleshooting } from "./Troubleshooting.tsx";

const group = () => page.getByText("Fehlerbehebung");
const codec = () => page.getByRole("combobox", { name: /Codec/ });

async function opened() {
  await render(
    <>
      <Troubleshooting />
      <ConfirmHost />
    </>,
  );
  await userEvent.click(group());
}

describe("troubleshooting settings", () => {
  beforeEach(resetMediaSettingsForTests);
  afterEach(() => {
    resetMediaSettingsForTests();
    useVoiceDiagnostics.setState(useVoiceDiagnostics.getInitialState());
  });

  it("starts closed", async () => {
    await render(<Troubleshooting />);
    const software = page.getByRole("switch", {
      name: "Video ohne Grafikkarte kodieren",
    });
    await expect.element(group()).toBeVisible();
    expect(software.query()).toBeNull();
    await userEvent.click(group());
    await expect.element(software).not.toBeChecked();
    await userEvent.click(software);
    expect(useMediaSettings.getState().videoEncoder).toBe("software");
  });

  it("says when the call does not allow the chosen codec", async () => {
    await opened();
    await userEvent.selectOptions(codec(), "VP8");
    expect(useMediaSettings.getState().preferredCodec).toBe("vp8");
    const room = (roomCodecs: string[]) =>
      useVoiceDiagnostics.setState({
        polling: { voice: true, watch: false },
        latest: {
          caps: { video: { roomCodecs, encoders: null, decodesAv1: null } },
        } as unknown as DiagnosticSample,
      });
    const note = page.getByText(
      "VP8 ist in diesem Anruf nicht möglich. Gelabber wählt den Codec automatisch.",
    );
    room(["video/vp8"]);
    expect(note.query()).toBeNull();
    room(["video/vp9"]);
    await expect.element(note).toBeVisible();
  });

  it("resets only after the question is confirmed", async () => {
    useMediaSettings.getState().patch({ inputGain: 1.5, audioInputId: "mic" });
    await opened();
    const reset = page.getByRole("button", {
      name: "Zurücksetzen",
    });
    const question = page.getByRole("alertdialog", {
      name: "Audio und Video zurücksetzen?",
    });
    await userEvent.click(reset);
    await userEvent.click(question.getByRole("button", { name: "Abbrechen" }));
    expect(useMediaSettings.getState().inputGain).toBe(1.5);

    await userEvent.click(reset);
    await userEvent.click(
      question.getByRole("button", { name: "Zurücksetzen" }),
    );
    await expect.element(question).not.toBeInTheDocument();
    expect(useMediaSettings.getState()).toMatchObject({
      inputGain: 1,
      audioInputId: "mic",
    });
  });
});
