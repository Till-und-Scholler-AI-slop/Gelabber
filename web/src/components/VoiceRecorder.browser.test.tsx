import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  onTestFinished,
  vi,
} from "vitest";
import { cdp, page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const sent = vi.hoisted(() => ({ mutate: vi.fn() }));
vi.mock("../messages/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../messages/queries.ts")>()),
  useSendMessage: () => sent,
}));
vi.mock("../gifs/queries.ts", () => ({
  useGifStatus: () => ({ data: { enabled: false } }),
}));
vi.mock("../messages/search.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../messages/search.ts")>()),
  messageContext: () => new Promise(() => {}),
}));

import { useSession } from "../auth/store.ts";
import { toneMicrophone } from "../messages/testTone.ts";
import { loadDraft } from "../messages/drafts.ts";
import { setReplyTarget } from "../messages/replyTarget.ts";
import type { Message } from "../messages/types.ts";
import { voiceOf } from "../messages/voiceMessage.ts";
import { useVoice } from "../voice/voiceStore.ts";
import { Composer } from "./Composer.tsx";
import { useToasts } from "./toasts.ts";
import "./chat.css";

type Touches = { x: number; y: number }[];
const touch = (type: string, touchPoints: Touches) =>
  (
    cdp() as unknown as {
      send: (method: string, params: object) => Promise<void>;
    }
  ).send("Input.dispatchTouchEvent", { type, touchPoints });

/** The microphones handed out, and one that waits for the user's answer. */
const microphones: MediaStream[] = [];
const released = () =>
  microphones.map((stream) =>
    stream.getTracks().every((track) => track.readyState === "ended"),
  );
let getUserMedia: ReturnType<typeof vi.fn>;
const opens = async () => {
  const stream = toneMicrophone();
  microphones.push(stream);
  return stream;
};

let channel = 0;
beforeEach(async () => {
  channel += 1;
  microphones.length = 0;
  sent.mutate.mockReset();
  useSession.setState({
    status: "authenticated",
    user: {
      id: "u1",
      email: "ada@example.com",
      name: "Ada",
      username: "ada",
      username_chosen: true,
      avatar_url: null,
      created_at: "2026-01-01T00:00:00.000Z",
      locale: "de",
    },
  });
  getUserMedia = vi.fn(opens);
  vi.spyOn(navigator.mediaDevices, "getUserMedia").mockImplementation(
    getUserMedia as typeof navigator.mediaDevices.getUserMedia,
  );
  // A page makes no sound before it was clicked.
  await userEvent.click(document.body);
});
afterEach(() => {
  useVoice.setState({ status: "idle" });
  useToasts.setState({ toasts: [] });
  vi.restoreAllMocks();
});

function Page({ id }: { id: string }) {
  return (
    <QueryClientProvider client={client}>
      <div className="lr-message-pane" style={{ paddingTop: 300 }}>
        <Composer
          handle={null}
          channelId={id}
          channelName="allgemein"
          canSend
          canSendFiles
          mention="#"
          author={{ id: "u1", name: "Ada", avatar_url: null }}
          attempts={[]}
          onSent={() => {}}
          onShowAttempt={() => {}}
        />
      </div>
    </QueryClientProvider>
  );
}
const client = new QueryClient();
async function open() {
  const screen = await render(<Page id={`v${channel}`} />);
  // The conversation puts the keyboard there a frame after it opened.
  await expect.element(field).toHaveFocus();
  return screen;
}

const mic = page.getByRole("button", { name: "Sprachnachricht aufnehmen" });
const bar = page.getByRole("group", { name: "Sprachnachricht aufnehmen" });
const field = page.getByRole("combobox");
const button = (name: string) => bar.getByRole("button", { name });
const says = (text: string) =>
  expect.element(page.getByRole("status").filter({ hasText: text }).first());
/** The clock runs: a message of a second can be sent. */
const recorded = () =>
  expect.element(page.getByRole("timer")).toHaveTextContent("0:01");
const opened = () => expect.poll(() => microphones.length).toBe(1);

const answered: Message = {
  id: "m1",
  channel_id: "c0",
  author: { id: "u2", name: "Bea", avatar_url: null },
  content: "Wer kommt mit?",
  created_at: "2026-11-27T18:00:00Z",
  edited_at: null,
  attachments: [],
  reactions: [],
  mentions: [],
  mention_everyone: false,
};

describe("recording with a click", () => {
  it("sends one message that keeps the reply, and gives the field back", async () => {
    setReplyTarget(`v${channel}`, answered);
    await open();
    await mic.click();
    await says("Aufnahme läuft").toBeInTheDocument();
    await expect.element(field).not.toBeInTheDocument();
    await recorded();
    await button("Senden").click();

    await expect.poll(() => sent.mutate.mock.calls.length).toBe(1);
    const [input] = sent.mutate.mock.calls[0]!;
    expect(input.content).toBe("");
    expect(input.replyTo.original.id).toBe("m1");
    expect(input.files).toHaveLength(1);
    expect(voiceOf(input.files[0])!.duration_ms).toBeGreaterThan(500);
    expect(loadDraft("u1", `v${channel}`).reply).toBeUndefined();
    expect(released()).toEqual([true]);
    await expect.element(field).toHaveFocus();
  });

  // The rule names what it hides (voiceMessage.css): a new part of the row
  // has to be named too.
  it("shows only the bar in the composer's row", async () => {
    await open();
    const shown = () =>
      [...document.querySelectorAll(".lr-composer-row > :not(.sr-only)")]
        .filter((part) => getComputedStyle(part).display !== "none")
        .map((part) => part.classList[0]);
    expect(shown()).toContain("lr-composer-attach");
    await mic.click();
    await expect.element(bar).toBeVisible();
    expect(shown()).toEqual(["lr-voice-bar"]);
  });

  it("drops it with Escape, from the button the keyboard is on", async () => {
    await open();
    (mic.element() as HTMLElement).focus();
    await userEvent.keyboard("{Enter}");
    await expect.element(button("Senden")).toHaveFocus();
    await says("Aufnahme läuft").toBeInTheDocument();
    await userEvent.keyboard("{Escape}");
    await expect.element(bar).not.toBeInTheDocument();
    await expect.element(field).toHaveFocus();
    expect(released()).toEqual([true]);
    expect(sent.mutate).not.toHaveBeenCalled();
  });

  it("is dropped with its microphone when the conversation is left", async () => {
    const screen = await open();
    await mic.click();
    await says("Aufnahme läuft").toBeInTheDocument();
    channel += 1;
    await screen.rerender(<Page id={`v${channel}`} />);
    expect(released()).toEqual([true]);
    await expect.element(bar).not.toBeInTheDocument();
    expect(sent.mutate).not.toHaveBeenCalled();
  });

  it("releases a microphone allowed only after the conversation was left", async () => {
    const answer = Promise.withResolvers<MediaStream>();
    getUserMedia.mockReturnValue(answer.promise);
    const screen = await open();
    await mic.click();
    await expect.poll(() => getUserMedia.mock.calls.length).toBe(1);
    await screen.unmount();
    answer.resolve(await opens());
    await expect.poll(released).toEqual([true]);
  });

  it("says that the browser blocks the microphone", async () => {
    getUserMedia.mockRejectedValue(new DOMException("no", "NotAllowedError"));
    await open();
    await mic.click();
    await expect
      .poll(() => useToasts.getState().toasts.map((toast) => toast.message))
      .toEqual([expect.stringContaining("Mikrofon")]);
    await expect.element(bar).not.toBeInTheDocument();
    await expect.element(mic).toBeVisible();
  });

  it("is offered only beside an empty field, and not in a call", async () => {
    await open();
    await field.fill("Hallo");
    await expect.element(mic).not.toBeInTheDocument();
    await field.fill("");
    useVoice.setState({ status: "joined" });
    await expect.element(mic).toHaveAttribute("aria-disabled", "true");
    await expect
      .element(mic)
      .toHaveAccessibleDescription(/Während eines Anrufs/);
    (mic.element() as HTMLElement).click();
    await expect.element(bar).not.toBeInTheDocument();
    expect(getUserMedia).not.toHaveBeenCalled();
  });

  it("stands in the place of a send button with nothing to send on a phone", async () => {
    const { innerWidth, innerHeight } = window;
    await page.viewport(390, 700);
    onTestFinished(() => page.viewport(innerWidth, innerHeight));
    await open();
    const group = document.querySelector<HTMLElement>(
      ".lr-composer-send-group",
    )!;
    await expect.element(mic).toBeVisible();
    await expect.element(group).not.toBeVisible();
    await field.fill("Hallo");
    await expect.element(group).toBeVisible();
    await expect.element(mic).not.toBeInTheDocument();
  });

  it("ends when a call starts, and can still be sent", async () => {
    await open();
    await mic.click();
    await says("Aufnahme läuft").toBeInTheDocument();
    useVoice.setState({ status: "joined" });
    await expect.element(bar).toMatchTextContent("Während eines Anrufs");
    expect(released()).toEqual([true]);
    expect(sent.mutate).not.toHaveBeenCalled();
    await button("Senden").click();
    await expect.poll(() => sent.mutate.mock.calls.length).toBe(1);
  });
});

describe("recording with a finger", () => {
  /** Puts a finger on the microphone. */
  async function press() {
    const box = mic.element().getBoundingClientRect();
    const frame = window.frameElement!.getBoundingClientRect();
    await touch("touchStart", [
      {
        x: frame.x + box.x + box.width / 2,
        y: frame.y + box.y + box.height / 2,
      },
    ]);
  }

  it("records while the button is held and sends on release", async () => {
    await open();
    await press();
    await expect.element(bar).toMatchTextContent("Zum Verwerfen wegziehen");
    await recorded();
    // Without it the on-screen keyboard would close and move the button.
    await expect.element(field).toHaveFocus();
    await touch("touchEnd", []);
    await expect.poll(() => sent.mutate.mock.calls.length).toBe(1);
    expect(released()).toEqual([true]);
    await expect.element(bar).not.toBeInTheDocument();
  });

  // Dispatched here: beside other pages at work, headless Chromium hands a
  // page no second move of one touch.
  it("drops it when the finger slid away", async () => {
    await open();
    const box = mic.element().getBoundingClientRect();
    const point = (type: string, slid: number) =>
      mic.element().dispatchEvent(
        new PointerEvent(type, {
          bubbles: true,
          pointerType: "touch",
          isPrimary: true,
          clientX: box.x + 10 - slid,
          clientY: box.y + 10,
        }),
      );
    point("pointerdown", 0);
    await opened();
    point("pointermove", 150);
    await expect.element(bar).toMatchTextContent("Loslassen zum Verwerfen");
    // Back on the button it would be sent again.
    point("pointermove", 20);
    await expect.element(bar).toMatchTextContent("Zum Verwerfen wegziehen");
    point("pointermove", 150);
    point("pointerup", 150);
    await expect.element(bar).not.toBeInTheDocument();
    await expect.poll(released).toEqual([true]);
    expect(sent.mutate).not.toHaveBeenCalled();
  });

  it("answers a short tap with how it works", async () => {
    await open();
    // The test's clock: on a busy machine the two touches come so far apart
    // that the tap is a hold (GEL-676).
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    onTestFinished(() => void vi.useRealTimers());
    await press();
    vi.advanceTimersByTime(200);
    await new Promise(requestAnimationFrame);
    expect(bar.query()).toBeNull();
    await touch("touchEnd", []);
    await says("Zum Aufnehmen gedrückt halten").toBeInTheDocument();
    vi.advanceTimersByTime(1_000);
    expect(getUserMedia).not.toHaveBeenCalled();
  });

  it("drops it when the system takes the finger away", async () => {
    await open();
    await press();
    await opened();
    await touch("touchCancel", []);
    await expect.element(bar).not.toBeInTheDocument();
    await expect.poll(released).toEqual([true]);
    expect(sent.mutate).not.toHaveBeenCalled();
  });

  it("does not record after a permission prompt took the finger", async () => {
    const answer = Promise.withResolvers<MediaStream>();
    getUserMedia.mockReturnValueOnce(answer.promise);
    await open();
    await press();
    await expect.poll(() => getUserMedia.mock.calls.length).toBe(1);
    window.dispatchEvent(new Event("blur"));
    await says("Zum Aufnehmen gedrückt halten").toBeInTheDocument();
    answer.resolve(await opens());
    await expect.poll(released).toEqual([true]);
    await expect.element(bar).not.toBeInTheDocument();
    await touch("touchEnd", []);

    await press();
    await recorded();
    await touch("touchEnd", []);
    await expect.poll(() => sent.mutate.mock.calls.length).toBe(1);
  });
});
