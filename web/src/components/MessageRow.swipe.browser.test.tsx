// A message swiped to the left is answered (GEL-341). The fingers here are
// sent as pointer events; smoke-phone-layout.mjs has the browser's own touch,
// with its scrolling.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

vi.mock("../api/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../api/client.ts")>()),
  api: () => new Promise(() => {}),
}));

import "../index.css";
import "./chat.css";
import { useSession } from "../auth/store.ts";
import { useInterfacePreferences } from "../interface/preferences.ts";
import { bindDraftAccount, loadDraft } from "../messages/drafts.ts";
import type { Message } from "../messages/types.ts";
import { resetEditDrafts, setEditDraft } from "./editDrafts.ts";
import { LONG_PRESS_MS } from "./longPress.ts";
import { MessageRow } from "./MessageRow.tsx";
import { finger } from "./touch.testing.ts";

const message: Message = {
  id: "m1",
  channel_id: "c1",
  author: { id: "u2", name: "Bea", avatar_url: null },
  content: "Treffen wir uns um acht?",
  created_at: "2026-11-27T18:00:00Z",
  edited_at: null,
  attachments: [],
  reactions: [],
  mentions: [],
  mention_everyone: false,
};

let vibrate: ReturnType<typeof vi.fn>;
beforeEach(async () => {
  await page.viewport(390, 700);
  bindDraftAccount(null);
  resetEditDrafts();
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
  vibrate = vi.fn(() => true);
  vi.spyOn(navigator, "vibrate").mockImplementation(
    vibrate as typeof navigator.vibrate,
  );
});
afterEach(async () => {
  vi.restoreAllMocks();
  useInterfacePreferences.setState({ reducedMotion: false });
  delete document.documentElement.dataset.reducedMotion;
  document.documentElement.style.removeProperty("--lr-ui-scale");
  await page.viewport(1280, 800);
});

async function renderRow(shown: Partial<Message> = {}, canSend = true) {
  const screen = await render(
    <QueryClientProvider client={new QueryClient()}>
      <MessageRow
        message={{ ...message, ...shown }}
        continued={false}
        mine={false}
        canSend={canSend}
        canReact
        canDelete={false}
        onEdit={() => {}}
        onDelete={() => {}}
      />
    </QueryClientProvider>,
  );
  const row = screen.container.querySelector<HTMLElement>(".lr-message-row")!;
  return { screen, row, left: () => row.getBoundingClientRect().left };
}

const answered = () => loadDraft("u1", "c1").reply?.original.id;
const swipe = (target: Element, dx = -80, dy = 4) => {
  const touch = finger(target);
  touch.down();
  touch.move(dx / 2, dy / 2);
  touch.move(dx, dy);
  touch.up();
};

describe("swiping a message to the left", () => {
  it("moves it with the finger and answers it, with the author notified", async () => {
    const { screen, row, left } = await renderRow();
    const icon = () => row.querySelector(".lr-message-swipe");
    const touch = finger(screen.getByText(message.content).element());
    touch.down();
    touch.move(-40, 3);
    await expect.poll(left).toBe(-40);
    expect(icon()).not.toBeNull();
    expect(vibrate).not.toHaveBeenCalled();
    touch.move(-70, 3);
    await expect.poll(left).toBe(-70);
    expect(answered()).toBeUndefined();
    touch.up();
    expect(loadDraft("u1", "c1").reply).toMatchObject({
      original: { id: "m1" },
      notify: true,
    });
    await expect.poll(left).toBe(0);
    await expect.poll(icon).toBeNull();
  });

  it("stays under the finger with a larger text size", async () => {
    document.documentElement.style.setProperty("--lr-ui-scale", "1.5");
    const { row, left } = await renderRow();
    const touch = finger(row);
    touch.down();
    touch.move(-60, 0);
    await expect.poll(() => Math.round(left())).toBe(-60);
    touch.up();
  });

  it("vibrates once, however often the finger passes the 60px", async () => {
    const { row } = await renderRow();
    const touch = finger(row);
    touch.down();
    for (const dx of [-30, -60, -90, -40, -70]) touch.move(dx, 0);
    touch.up();
    expect(vibrate).toHaveBeenCalledOnce();
  });

  it("does nothing when let go before 60px or after moving back", async () => {
    const { row, left } = await renderRow();
    swipe(row, -59);
    const touch = finger(row);
    touch.down();
    touch.move(-90, 0);
    touch.move(-30, 0);
    touch.up();
    expect(answered()).toBeUndefined();
    await expect.poll(left).toBe(0);
  });

  it("leaves scrolling alone, also when the browser takes over", async () => {
    const { row, left } = await renderRow();
    swipe(row, -70, 90);
    const touch = finger(row);
    touch.down();
    touch.move(-80, 0);
    touch.cancel();
    touch.up();
    expect(answered()).toBeUndefined();
    await expect.poll(left).toBe(0);
  });

  it("ends with a second finger", async () => {
    const { row, left } = await renderRow();
    const touch = finger(row);
    touch.down();
    touch.move(-80, 0);
    finger(row).down({ pointerId: 8, isPrimary: false });
    touch.move(-90, 0);
    touch.up();
    expect(answered()).toBeUndefined();
    await expect.poll(left).toBe(0);
  });

  it("is for fingers, and not for the 20px at the screen's left edge", async () => {
    const { row } = await renderRow();
    const mouse = finger(row);
    mouse.down({ pointerType: "mouse" });
    mouse.move(-80, 0);
    mouse.up();
    const edge = finger(row);
    edge.down({ clientX: 20 });
    edge.move(-80, 0);
    edge.up();
    expect(answered()).toBeUndefined();
  });

  it("goes back at once with reduced motion", async () => {
    useInterfacePreferences.setState({ reducedMotion: true });
    document.documentElement.dataset.reducedMotion = "true";
    const { row, left } = await renderRow();
    const touch = finger(row);
    touch.down();
    touch.move(-70, 0);
    await expect.poll(left).toBe(-70);
    touch.up();
    await expect.poll(() => row.dataset.swipe).not.toBe("armed");
    expect(row.getAnimations()).toEqual([]);
    expect(left()).toBe(0);
  });
});

describe("one finger does one thing", () => {
  it("a swipe opens no menu, however long it takes", async () => {
    const { row } = await renderRow();
    const touch = finger(row);
    touch.down();
    touch.move(-30, 0);
    await new Promise((done) => setTimeout(done, LONG_PRESS_MS + 50));
    expect(page.getByRole("menu").query()).toBeNull();
    touch.move(-70, 0);
    touch.up();
    expect(answered()).toBe("m1");
  });

  it("a finger that held the message and then moves answers nothing", async () => {
    const { row } = await renderRow();
    const touch = finger(row);
    touch.down();
    await expect.element(page.getByRole("menu")).toBeVisible();
    touch.move(-80, 0);
    touch.up();
    expect(answered()).toBeUndefined();
  });
});

describe("what is not swiped", () => {
  it.each<[string, Partial<Message>, boolean]>([
    ["a message in a read-only channel", {}, false],
    ["a message on its way", { id: "tmp:1" }, true],
    [
      "a line of the server's own",
      { system: { kind: "member_joined", params: {} } },
      true,
    ],
  ])("%s", async (_, shown, canSend) => {
    const { row, left } = await renderRow(shown, canSend);
    const touch = finger(row);
    touch.down();
    touch.move(-80, 0);
    expect(row.querySelector(".lr-message-swipe")).toBeNull();
    expect(left()).toBe(0);
    touch.up();
    expect(answered()).toBeUndefined();
  });

  it("a message being edited", async () => {
    setEditDraft("c1", "m1", "Neu");
    const { row } = await renderRow();
    swipe(row);
    expect(answered()).toBeUndefined();
  });

  it("a code block, which scrolls sideways itself; the text beside it is", async () => {
    const { screen, row } = await renderRow({
      content: "Davor\n```\nconst weit = 1;\n```",
    });
    swipe(screen.getByText("const weit = 1;").element());
    expect(answered()).toBeUndefined();
    swipe(row.querySelector("p, .lr-message-author")!);
    expect(answered()).toBe("m1");
  });
});
