import { afterEach, beforeAll, beforeEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const sounds = vi.hoisted(() => ({}) as Record<string, string>);
vi.mock("../messages/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../messages/api.ts")>()),
  attachmentUrl: (id: string) => sounds[id],
}));

import { toneMicrophone } from "../messages/testTone.ts";
import type { Attachment, Voice } from "../messages/types.ts";
import { voiceOf } from "../messages/voiceMessage.ts";
import { stopVoicePlayback } from "../messages/voicePlayer.ts";
import { createVoiceRecorder } from "../messages/voiceRecorder.ts";
import { AttachmentList } from "./Attachments.tsx";
import "./chat.css";

/** Recorded by this browser the way the composer does it. */
let voice: Voice;
beforeAll(async () => {
  // A page makes no sound before it was clicked.
  await userEvent.click(document.body);
  const context = new AudioContext();
  const recorder = createVoiceRecorder(
    (error) => {
      throw error;
    },
    async () => ({
      stream: toneMicrophone(),
      level: () => 0,
      release: () => {},
    }),
  );
  await recorder.start();
  // As long as the recording has to be: a second hand, not a wait.
  const end = context.currentTime + 2.5;
  await vi.waitUntil(() => context.currentTime >= end, 10_000);
  const file = (await recorder.take())!;
  voice = voiceOf(file)!;
  sounds.one = sounds.two = URL.createObjectURL(file);
  sounds.broken = URL.createObjectURL(new Blob(["kein Ton"]));
});

/** The elements that play, to see where the sound itself stands. */
const audios: HTMLMediaElement[] = [];
beforeEach(() => {
  audios.length = 0;
  const play = HTMLMediaElement.prototype.play;
  vi.spyOn(HTMLMediaElement.prototype, "play").mockImplementation(function (
    this: HTMLMediaElement,
  ) {
    audios.push(this);
    return play.call(this);
  });
});
afterEach(() => {
  stopVoicePlayback();
  vi.restoreAllMocks();
});

const message = (id: string): Attachment => ({
  id,
  filename: "Sprachnachricht.webm",
  content_type: "audio/webm",
  size: 2048,
  voice,
});
const row = (nth = 0) => page.getByRole("group").nth(nth);
const play = (nth = 0) => row(nth).getByRole("button", { name: "Abspielen" });
const pause = (nth = 0) => row(nth).getByRole("button", { name: "Pausieren" });
const slider = (nth = 0) => row(nth).getByRole("slider");
const position = () => Number(slider().element().ariaValueNow);

it("plays a recording and starts over at its end", async () => {
  expect(voice.duration_ms).toBeGreaterThan(2_000);
  expect(voice.duration_ms).toBeLessThan(4_000);
  await render(<AttachmentList attachments={[message("one")]} />);
  const { duration_ms } = voice;
  const length = `0:0${Math.round(duration_ms / 1000)}`;
  await expect
    .element(page.getByRole("group", { name: `Sprachnachricht (${length})` }))
    .toHaveTextContent(length);
  await expect
    .element(page.getByText("Sprachnachricht.webm"))
    .not.toBeInTheDocument();
  await expect
    .element(page.getByRole("link", { name: "Herunterladen" }))
    .toHaveAttribute("href", "/api/attachments/one?download=1");

  await play().click();
  await expect.element(pause()).toBeVisible();
  await expect.poll(position).toBeGreaterThan(0);
  await expect.element(play(), { timeout: 8_000 }).toBeVisible();
  expect(position()).toBe(0);
});

it("moves the sound itself with a click and the keyboard", async () => {
  await render(<AttachmentList attachments={[message("one")]} />);
  const track = slider().element().getBoundingClientRect();
  await slider().click({ position: { x: track.width * 0.5, y: 5 } });
  const wanted = (voice.duration_ms / 1000) * 0.5;
  await play().click();
  const [audio] = audios;
  await expect.poll(() => audio!.currentTime).toBeGreaterThan(wanted - 0.05);

  await pause().click();
  (slider().element() as HTMLElement).focus();
  await userEvent.keyboard("{Home}");
  expect(position()).toBe(0);
  await expect.poll(() => audio!.currentTime).toBe(0);
  await userEvent.keyboard("{ArrowRight}");
  expect(position()).toBeGreaterThan(1);
  await userEvent.keyboard("{ArrowLeft}");
  expect(position()).toBe(0);
});

it("plays one at a time", async () => {
  await render(
    <AttachmentList attachments={[message("one"), message("two")]} />,
  );
  await play(0).click();
  await expect.element(pause(0)).toBeVisible();
  await play(1).click();
  await expect.element(pause(1)).toBeVisible();
  await expect.element(play(0)).toBeVisible();
  expect(audios.map((audio) => audio.paused)).toEqual([true, false]);
});

it("becomes a download when the browser fails to play it", async () => {
  await render(<AttachmentList attachments={[message("broken")]} />);
  await play().click();
  await expect
    .element(page.getByRole("link", { name: /Sprachnachricht \(0:0\d\)/ }))
    .toHaveAttribute("download", "Sprachnachricht.webm");
});
