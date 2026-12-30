import { useRef } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import {
  noteAudioProcessing,
  onNoiseFilterRetry,
  useAudioProcessing,
} from "../voice/audioProcessing.ts";
import { openCallSettings } from "../voice/callBar.ts";
import { MicrophoneSettings } from "../voice/QuickCallSettings.tsx";
import { useInstallation } from "../pwa/install.ts";
import { useVoice } from "../voice/session.ts";
import { useMediaSettings } from "../voice/settings.ts";
import { useSilentMic } from "../voice/silentMic.ts";
import { IDLE_VOICE } from "../voice/voiceStore.ts";
import { VoiceControls } from "./VoiceControls.tsx";
import { scopeGeneration } from "../auth/scope.ts";
import { queryClient, setQueryScope } from "../queryClient.ts";
import { serverKeys } from "../servers/queries.ts";
import type { Permission, ServerDetail } from "../servers/types.ts";
import { CallAnnouncement, SilentMicBubble } from "./VoiceSessionControls.tsx";

const input = () => page.getByRole("dialog", { name: "Eingabeeinstellungen" });
const output = () => page.getByRole("dialog", { name: "Ausgabeeinstellungen" });
const arrow = (name: string) => page.getByRole("button", { name, exact: true });
const notice = () => page.getByRole("status");

/** The call bar's controls and its notice, as the dock holds them. */
function Bar() {
  const silent = useSilentMic((s) => s.silent && !s.dismissed);
  const bar = useRef<HTMLElement>(null);
  return (
    <section ref={bar} className="voice-session-dock">
      <VoiceControls />
      {silent ? <SilentMicBubble bar={bar} /> : null}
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
    useSilentMic.setState({ silent: false, dismissed: false, back: false });
    useVoice.setState({ ...IDLE_VOICE });
    useMediaSettings.getState().patch({ processingMode: "enhanced" });
  });

  // Design review F11-F13: each arrow opens what belongs to its button.
  it("open the microphone's settings from its arrow", async () => {
    await render(<Bar />);
    expect(input().query()).toBeNull();
    await userEvent.click(arrow("Eingabeeinstellungen"));
    await expect.element(input()).toBeVisible();
    await expect
      .element(arrow("Eingabeeinstellungen"))
      .toHaveAttribute("aria-expanded", "true");
    // Opened with the pointer, the panel holds the focus: no ring on the
    // microphone's select (GEL-515, F30).
    await expect
      .poll(() => input().element().contains(document.activeElement))
      .toBe(true);
    await expect
      .element(input().getByRole("combobox", { name: "Mikrofon" }))
      .not.toHaveFocus();
    // The level the others hear.
    await expect
      .element(
        input().getByRole("meter", { name: "Pegel, den die anderen hören" }),
      )
      .toBeVisible();
    // No volumes and no camera here: they are the headset's and the page's.
    for (const name of ["Anrufe", "Live-Ton"])
      expect(input().getByRole("slider", { name }).query()).toBeNull();
    expect(
      input().getByRole("combobox", { name: "Kamera" }).query(),
    ).toBeNull();

    // Off and on again, the filter is the one chosen in the settings.
    useMediaSettings.getState().patch({ processingMode: "strong" });
    const filter = input().getByRole("switch", { name: "Rauschfilter" });
    await expect.element(filter).toBeChecked();
    await userEvent.click(filter);
    expect(useMediaSettings.getState().processingMode).toBe("original");
    await userEvent.click(filter);
    expect(useMediaSettings.getState().processingMode).toBe("strong");

    // The same arrow closes them again.
    await userEvent.click(arrow("Eingabeeinstellungen"));
    await expect
      .element(arrow("Eingabeeinstellungen"))
      .toHaveAttribute("aria-expanded", "false");
  });

  // GEL-233: a filter that runs other than chosen is seen in the call.
  it("mark the microphone while the noise filter falls back, with another try", async () => {
    const mic = () => page.getByRole("button", { name: "Stummschalten" });
    useAudioProcessing.setState({
      requested: "enhanced",
      actual: "enhanced",
      message: "Standard",
    });
    await render(<Bar />);
    // The chosen filter runs: no mark, no line beyond its hint.
    await expect.element(mic()).not.toHaveAccessibleDescription();
    expect(mic().element().querySelector(".voice-control-dot")).toBeNull();

    // RNNoise failed in the call: the browser's filters stand in.
    useAudioProcessing.setState({ actual: "browser", standIn: "error" });
    await expect
      .element(mic())
      .toHaveAccessibleDescription("Dein Rauschfilter läuft nicht wie gewählt");
    expect(mic().element().querySelector(".voice-control-dot")).not.toBeNull();
    await userEvent.click(arrow("Eingabeeinstellungen"));
    await expect
      .element(
        input().getByText(
          "Statt „Standard“ laufen die Rauschfilter des Browsers. Der Filter ist ausgefallen. Versuche es noch einmal.",
        ),
      )
      .toBeVisible();
    const retried = vi.fn();
    const stop = onNoiseFilterRetry(retried);
    await userEvent.click(
      input().getByRole("button", { name: "Erneut versuchen" }),
    );
    expect(retried).toHaveBeenCalledOnce();
    stop();

    // Where this browser cannot run it, another try would not help.
    useAudioProcessing.setState({ standIn: "unsupported" });
    await expect
      .element(
        input().getByText(
          "Statt „Standard“ laufen die Rauschfilter des Browsers. Dieser Browser kann ihn nicht.",
        ),
      )
      .toBeVisible();
    expect(
      input().getByRole("button", { name: "Erneut versuchen" }).query(),
    ).toBeNull();

    // Back on the chosen filter, the mark goes.
    useAudioProcessing.setState({ actual: "enhanced", standIn: null });
    await expect.element(mic()).not.toHaveAccessibleDescription();
  });

  it("open the speaker and the volumes from the headset's arrow", async () => {
    await render(<Bar />);
    await userEvent.click(arrow("Ausgabeeinstellungen"));
    await expect.element(output()).toBeVisible();
    await expect
      .element(arrow("Ausgabeeinstellungen"))
      .toHaveAttribute("aria-expanded", "true");
    // Opened with the pointer, the panel holds the focus.
    await expect
      .poll(() => output().element().contains(document.activeElement))
      .toBe(true);
    await expect
      .element(output().getByRole("combobox", { name: "Lautsprecher" }))
      .not.toHaveFocus();
    const volume = output().getByRole("slider", { name: "Alle: Lautstärke" });
    await expect.element(volume).toBeEnabled();
    expect(
      output().getByRole("combobox", { name: "Mikrofon" }).query(),
    ).toBeNull();
    // Design review F20: the same volumes as the bar's other popovers,
    // which deafening switches off.
    useVoice.setState({ deafened: true, muted: true });
    await expect.element(volume).toBeDisabled();
    await expect.element(output().getByText("Taubgeschaltet.")).toBeVisible();
  });

  it("open on the microphone from the notice of a silent one, which can be put away", async () => {
    await render(<Bar />);
    expect(notice().query()).toBeNull();
    useSilentMic.setState({ silent: true });
    await expect.element(notice().getByText("Niemand hört dich")).toBeVisible();
    // Design review F3: the microphone carries the mark as well.
    await expect
      .element(page.getByRole("button", { name: "Stummschalten" }))
      .toHaveAccessibleDescription("Dein Mikrofon sendet keinen Ton");
    // From the keyboard, the microphone's select takes the focus.
    notice().getByRole("button", { name: "Mikrofon wählen" }).element().focus();
    await userEvent.keyboard("{Enter}");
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
      .toHaveTextContent("Dein Mikrofon ist still. Wähle ein anderes.");
  });

  // GEL-515 (F4): the microphone sending again is said as well.
  it("say to a screen reader that the microphone sends again", async () => {
    function Announcer() {
      const voice = useVoice();
      const silent = useSilentMic((s) => s.silent && !s.dismissed);
      const back = useSilentMic((s) => s.back);
      return (
        <CallAnnouncement voice={voice} micSilent={silent} micBack={back} />
      );
    }
    await render(<Announcer />);
    const region = page.getByRole("status");
    useSilentMic.setState({ silent: true });
    await expect
      .element(region)
      .toHaveTextContent("Dein Mikrofon ist still. Wähle ein anderes.");
    useSilentMic.setState({ silent: false, back: true });
    await expect.element(region).toHaveTextContent("Mikrofon sendet wieder");
  });

  // GEL-515 (F30): from the keyboard the first field takes the focus and
  // shows its ring, as a keyboard user expects.
  it("give the first field the focus when opened from the keyboard", async () => {
    await render(<Bar />);
    arrow("Eingabeeinstellungen").element().focus();
    await userEvent.keyboard("{Enter}");
    await expect
      .element(input().getByRole("combobox", { name: "Mikrofon" }))
      .toHaveFocus();
    await userEvent.keyboard("{Escape}");
    arrow("Ausgabeeinstellungen").element().focus();
    await userEvent.keyboard("{Enter}");
    await expect
      .element(output().getByRole("combobox", { name: "Lautsprecher" }))
      .toHaveFocus();
  });

  // GEL-515 (F18, F19, F31): the arrow that owns the open panel shows it;
  // the carets in the bar's full muted colour; a ring that stays inside.
  it("show which arrow is open, in full colour, with the ring inside", async () => {
    await render(<Bar />);
    const mic = arrow("Eingabeeinstellungen").element();
    const caret = () => mic.querySelector("svg")!;
    expect(getComputedStyle(caret()).opacity).toBe("1");
    expect(getComputedStyle(caret()).rotate).toBe("180deg");
    // The page's tokens are not loaded here: give the hover fill one.
    mic.closest("section")!.style.setProperty("--lr-hover", "rgb(1, 2, 3)");
    expect(getComputedStyle(mic).backgroundColor).not.toBe("rgb(1, 2, 3)");
    await userEvent.click(mic);
    await expect.element(input()).toBeVisible();
    await userEvent.unhover(mic);
    expect(getComputedStyle(caret()).rotate).toBe("0deg");
    expect(getComputedStyle(mic).backgroundColor).toBe("rgb(1, 2, 3)");
    const other = arrow("Ausgabeeinstellungen").element();
    expect(getComputedStyle(other.querySelector("svg")!).rotate).toBe("180deg");
    await userEvent.keyboard("{Escape}");
    await expect.element(input()).not.toBeInTheDocument();
    // From the keyboard the ring sits inside the 24px arrow, off the
    // microphone 2px beside it.
    mic.focus();
    await userEvent.keyboard("{Shift>}{Tab}{/Shift}{Tab}");
    expect(document.activeElement).toBe(mic);
    expect(getComputedStyle(mic).outlineOffset).toBe("-2px");
  });

  // GEL-515 (F21): "Mikrofon wählen" leads to the same place from the
  // notice and from "Kein Mikrofon".
  it("choose another microphone from Kein Mikrofon in the microphone's settings", async () => {
    useVoice.setState({ mic: "unavailable" });
    await render(<Bar />);
    await userEvent.click(page.getByRole("button", { name: "Kein Mikrofon" }));
    await userEvent.click(
      page.getByRole("button", { name: "Mikrofon wählen" }),
    );
    await expect.element(input()).toBeVisible();
    await expect
      .element(arrow("Eingabeeinstellungen"))
      .toHaveAttribute("aria-expanded", "true");
  });

  // GEL-515 (F24): one microphone found says so under the select.
  it("say when no other microphone was found", async () => {
    const device = (deviceId: string, label: string) =>
      ({
        deviceId,
        groupId: deviceId,
        kind: "audioinput",
        label,
      }) as MediaDeviceInfo;
    const list = vi
      .spyOn(navigator.mediaDevices, "enumerateDevices")
      .mockResolvedValue([
        device("default", "Default - Headset"),
        device("headset", "Headset"),
      ]);
    try {
      const screen = await render(<Bar />);
      await userEvent.click(arrow("Eingabeeinstellungen"));
      await expect
        .element(input().getByText("Kein weiteres Mikrofon gefunden."))
        .toBeVisible();
      await expect
        .element(input().getByRole("combobox", { name: "Mikrofon" }))
        .toHaveDisplayValue("Headset (Standard)");
      await userEvent.keyboard("{Escape}");
      await screen.unmount();
      list.mockResolvedValue([
        device("default", "Default - Headset"),
        device("headset", "Headset"),
        device("webcam", "Webcam"),
      ]);
      await render(<Bar />);
      await userEvent.click(arrow("Eingabeeinstellungen"));
      await expect.element(input()).toBeVisible();
      await expect
        .element(input().getByRole("option", { name: "Webcam" }))
        .toBeInTheDocument();
      expect(
        input().getByText("Kein weiteres Mikrofon gefunden.").query(),
      ).toBeNull();
    } finally {
      list.mockRestore();
    }
  });

  // GEL-515 review: a panel opened again before it went (still mounted)
  // hands the first focus over cleanly, the old mark does not linger.
  it("pass the first focus between the panel and its field when opened again", async () => {
    const panel = (focusField: boolean) => (
      <MicrophoneSettings focusField={focusField} onMore={() => {}} />
    );
    const screen = await render(panel(false));
    const root = () => document.querySelector(".voice-quick")!;
    const select = () =>
      screen.getByRole("combobox", { name: "Mikrofon" }).element();
    expect(root().hasAttribute("autofocus")).toBe(true);
    expect(select().hasAttribute("autofocus")).toBe(false);
    await screen.rerender(panel(true));
    expect(root().hasAttribute("autofocus")).toBe(false);
    expect(select().hasAttribute("autofocus")).toBe(true);
    await screen.rerender(panel(false));
    expect(root().hasAttribute("autofocus")).toBe(true);
    expect(select().hasAttribute("autofocus")).toBe(false);
  });

  it("do not open by themselves in the next call", async () => {
    const first = await render(<Bar />);
    await userEvent.click(arrow("Eingabeeinstellungen"));
    await expect.element(input()).toBeVisible();
    await first.unmount();
    await render(<Bar />);
    await expect
      .element(arrow("Eingabeeinstellungen"))
      .toHaveAttribute("aria-expanded", "false");
    expect(input().query()).toBeNull();
  });
});

// GEL-84: a role may let its members only listen, keep the camera off or
// hold push-to-talk.
describe("the call bar in a server that allows less", () => {
  const allow = (...permissions: Permission[]) =>
    queryClient.setQueryData(
      serverKeys.detail("u-self", scopeGeneration(), "s"),
      { id: "s", role: "member", permissions } as unknown as ServerDetail,
    );
  const mute = () => page.getByRole("button", { name: "Stummschalten" });
  const camera = () =>
    page.getByRole("button", { name: "Kamera", exact: true });

  beforeEach(() => {
    setQueryScope("u-self", scopeGeneration());
    useVoice.setState({
      ...IDLE_VOICE,
      status: "joined",
      serverId: "s",
      channelId: "c",
      muted: true,
    });
  });
  afterEach(() => {
    openCallSettings(null);
    queryClient.clear();
    setQueryScope(null, 0);
    useVoice.setState({ ...IDLE_VOICE });
    useMediaSettings
      .getState()
      .patch({ voiceInput: "activity", shortcuts: {} });
  });

  it("locks the microphone muted without speak, and says why", async () => {
    allow("join_voice", "camera", "voice_activity");
    await render(<Bar />);
    await expect.element(mute()).toHaveAttribute("aria-pressed", "true");
    await expect.element(mute()).toHaveAttribute("aria-disabled", "true");
    await expect
      .element(mute())
      .toHaveAccessibleDescription(
        "Du darfst auf diesem Server nicht sprechen.",
      );

    // The role gives speaking back: the microphone is the user's again.
    allow("join_voice", "speak", "camera", "voice_activity");
    await expect.element(mute()).not.toHaveAttribute("aria-disabled");
  });

  // GEL-92: the call's channel lets only some roles speak.
  it("locks the microphone in a channel where only other roles speak, and names them", async () => {
    const role = (id: string, name: string, position: number) => ({
      id,
      name,
      position,
      permissions: [],
    });
    const withRoles = (own: string[]) =>
      queryClient.setQueryData(
        serverKeys.detail("u-self", scopeGeneration(), "s"),
        {
          id: "s",
          role: "member",
          permissions: ["join_voice", "speak", "voice_activity"],
          roles: [role("r-team", "Team", 1), role("r-mod", "Moderation", 0)],
          members: [{ user_id: "u-self", role_ids: own }],
          channels: [
            {
              id: "c",
              kind: "voice",
              send_limited: true,
              send_role_ids: ["r-mod", "r-team"],
            },
          ],
        } as unknown as ServerDetail,
      );
    withRoles([]);
    await render(<Bar />);
    await expect.element(mute()).toHaveAttribute("aria-pressed", "true");
    await expect.element(mute()).toHaveAttribute("aria-disabled", "true");
    await expect
      .element(mute())
      .toHaveAccessibleDescription(
        "Nur Moderation und Team können hier sprechen.",
      );

    // Given one of the roles mid-call: the microphone is the user's again.
    withRoles(["r-team"]);
    await expect.element(mute()).not.toHaveAttribute("aria-disabled");
  });

  it("shows no camera button without camera", async () => {
    allow("join_voice", "speak", "camera", "voice_activity");
    await render(<Bar />);
    await expect.element(camera()).toBeVisible();
    allow("join_voice", "speak", "voice_activity");
    await expect.poll(() => camera().query()).toBeNull();
  });

  it("offers only push-to-talk without voice_activity, and says why", async () => {
    allow("join_voice", "speak", "camera");
    await render(<Bar />);
    await userEvent.click(arrow("Eingabeeinstellungen"));
    // Nothing to choose from, only the key it needs.
    await expect
      .element(input().getByText("Ohne Taste bleibst du stumm."))
      .toBeVisible();
    useMediaSettings
      .getState()
      .patch({ shortcuts: { pushToTalk: { key: "F9", label: "F9" } } });
    await expect
      .element(input().getByText("Push-to-Talk", { exact: true }))
      .toBeVisible();
    await expect
      .element(input().getByText("Dieser Server erlaubt nur Push-to-Talk."))
      .toBeVisible();
    expect(useMediaSettings.getState().voiceInput).toBe("activity");
  });
});

// GEL-352: a phone's browser shares no screen, and the call bar says so.
describe("Live gehen where the browser shares no screen", () => {
  const live = () => page.getByRole("button", { name: /^Live gehen/ });
  const mute = () => page.getByRole("button", { name: "Stummschalten" });
  const sheet = () => page.getByRole("dialog", { name: "Live gehen" });

  beforeEach(() => {
    Object.defineProperty(navigator.mediaDevices, "getDisplayMedia", {
      value: undefined,
      configurable: true,
    });
    useVoice.setState({
      ...IDLE_VOICE,
      status: "joined",
      serverId: "s",
      channelId: "c",
    });
  });
  afterEach(() => {
    Reflect.deleteProperty(navigator.mediaDevices, "getDisplayMedia");
    useInstallation.setState(useInstallation.getInitialState(), true);
    useVoice.setState({ ...IDLE_VOICE });
  });

  it("is unavailable on a phone and a press says where it works, whatever the rights", async () => {
    useInstallation.setState({ mobile: true, secure: true });
    await render(<Bar />);
    await expect
      .element(live())
      .toHaveAccessibleName("Live gehen, nur am Computer");
    await expect.element(live()).toHaveAttribute("aria-disabled", "true");
    live().element().focus();
    await userEvent.keyboard("{Enter}");
    await expect
      .element(sheet().getByText("Live gehen kannst du nur am Computer."))
      .toBeVisible();
    await userEvent.keyboard("{Escape}");
    await expect.poll(() => sheet().query()).toBeNull();
    await expect.element(live()).toHaveFocus();
  });

  it.each([
    ["a computer", { mobile: false, secure: true }],
    ["a phone on a page without HTTPS", { mobile: true, secure: false }],
  ])("is not there on %s", async (_, device) => {
    useInstallation.setState(device);
    await render(<Bar />);
    await expect.element(mute()).toBeVisible();
    expect(live().query()).toBeNull();
  });
});
