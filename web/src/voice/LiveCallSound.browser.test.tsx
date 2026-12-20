// GEL-230: a whole screen with system sound sends the call back to the others
// where the browser cannot leave this page out. The bar says so.

import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { ReactNode } from "react";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  useNavigate: () => vi.fn(),
  Link: ({ children }: { children: ReactNode }) => <a href="#">{children}</a>,
}));
const callServer = vi.hoisted(() => ({
  data: {
    id: "srv",
    role: "member",
    permissions: ["join_voice", "speak", "go_live"],
    members: [],
    channels: [{ id: "sofa", name: "Sofa" }],
  },
}));
vi.mock("../servers/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/queries.ts")>()),
  useServer: () => callServer,
  useRawServer: () => callServer,
}));

import { VoiceSessionControls } from "../components/VoiceSessionControls.tsx";
import { switchLiveSource } from "./liveSource.ts";
import {
  configureVoice,
  resetVoiceForTests,
  toggleShare,
  useVoice,
} from "./session.ts";
import { resetMediaSettingsForTests, useMediaSettings } from "./settings.ts";

/** What the picker hands over next. */
let surface = "monitor";
let context: AudioContext;

/** A capture of `surface` with a picture and a sound of its own. */
function capture(): MediaStream {
  const canvas = document.createElement("canvas");
  canvas.getContext("2d")!.fillRect(0, 0, 10, 10);
  const [video] = canvas.captureStream().getVideoTracks();
  const settings = { ...video!.getSettings(), displaySurface: surface };
  video!.getSettings = () => settings;
  const [audio] = context
    .createMediaStreamDestination()
    .stream.getAudioTracks();
  return new MediaStream([video!, audio!]);
}

beforeEach(() => {
  surface = "monitor";
  context = new AudioContext();
  vi.spyOn(navigator.mediaDevices, "getSupportedConstraints").mockReturnValue({
    echoCancellation: true,
  });
  useMediaSettings.getState().patch({ sourceAudioShare: "on" });
  configureVoice({
    userId: () => "me",
    gateway: {
      send: () => {},
      onSig: () => () => {},
      onErr: () => () => {},
      onReady: () => () => {},
      onAccount: () => () => {},
    },
    getDisplayMedia: async () => capture(),
    firstPicture: async () => {},
  });
  useVoice.setState({
    status: "joined",
    connection: "connected",
    serverId: "srv",
    channelId: "sofa",
    channelName: "Sofa",
  });
});
afterEach(async () => {
  resetVoiceForTests();
  resetMediaSettingsForTests();
  vi.restoreAllMocks();
  await context.close();
});

const warning = () =>
  page.getByText("Andere hören ihre Stimmen in deinem Live", { exact: false });
const sound = () =>
  useVoice.getState().localScreen?.getAudioTracks()[0]?.readyState;

it("ends the sound of this Live alone", async () => {
  await render(<VoiceSessionControls />);
  toggleShare();
  await expect.element(warning()).toBeVisible();
  expect(sound()).toBe("live");

  await page.getByRole("button", { name: "Ton ausschalten" }).click();

  await expect.element(warning()).not.toBeInTheDocument();
  expect(sound()).toBe("ended");
  expect(useVoice.getState().sharing).toBe(true);
  expect(useVoice.getState().localScreen!.getVideoTracks()[0]!.readyState).toBe(
    "live",
  );
  // "Ton mitsenden" is the choice for every Live.
  expect(useMediaSettings.getState().sourceAudioShare).toBe("on");
});

it("stays closed until the next Live", async () => {
  await render(<VoiceSessionControls />);
  toggleShare();
  await expect.element(warning()).toBeVisible();
  await page.getByRole("button", { name: "Hinweis schließen" }).click();
  await expect.element(warning()).not.toBeInTheDocument();
  expect(sound()).toBe("live");

  // A window in between, and the whole screen again.
  for (surface of ["window", "monitor"]) {
    const before = useVoice.getState().localScreen;
    await switchLiveSource();
    await expect.poll(() => useVoice.getState().localScreen).not.toBe(before);
    expect(useVoice.getState().sourceAudio.s).toBe("sharing");
  }
  await expect.element(warning()).not.toBeInTheDocument();

  toggleShare();
  await expect.poll(() => useVoice.getState().localScreen).toBe(null);
  toggleShare();
  await expect.element(warning()).toBeVisible();
});
