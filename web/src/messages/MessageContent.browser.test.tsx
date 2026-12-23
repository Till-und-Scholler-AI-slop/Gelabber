// Emoji names on hover (GEL-177), with one subscription per message instead
// of one per emoji (GEL-522).
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import { setLocale } from "../i18n/locale.ts";
import { useToasts } from "../components/toasts.ts";
import { serverKeys } from "../servers/queries.ts";
import {
  emojiTitleSubscribersForTests,
  resetEmojiTitlesForTests,
} from "./emojiTitles.ts";
import { MessageContent } from "./MessageContent.tsx";
import "../components/chat.css";

afterEach(() => {
  resetEmojiTitlesForTests();
  setLocale("de", { persist: false });
});

it("names every emoji of the message once a hover loaded the names", async () => {
  const screen = await render(<MessageContent content={"Hi 👍 🎉"} />);
  const [thumbs, party] = screen.container.querySelectorAll(".lr-emoji");
  expect(thumbs.getAttribute("title")).toBeNull();
  thumbs.dispatchEvent(new PointerEvent("pointerover", { bubbles: true }));
  await expect.poll(() => thumbs.getAttribute("title")).toBe(":daumen_hoch:");
  expect(party.getAttribute("title")).toMatch(/^:.+:$/);
});

it("names the emoji in a spoiler once it is revealed", async () => {
  const screen = await render(
    <>
      <MessageContent content={"👍"} />
      <MessageContent content={"||🎉||"} />
    </>,
  );
  screen.container
    .querySelector(".lr-emoji")!
    .dispatchEvent(new PointerEvent("pointerover", { bubbles: true }));
  await expect
    .poll(() =>
      screen.container.querySelector(".lr-emoji")!.getAttribute("title"),
    )
    .toBe(":daumen_hoch:");
  const hidden = screen.container.querySelector(".lr-md-spoiler .lr-emoji")!;
  expect(hidden.getAttribute("title")).toBeNull();
  await screen.getByRole("button", { name: "Spoiler anzeigen" }).click();
  expect(
    screen.container
      .querySelector(".lr-md-spoiler .lr-emoji")!
      .getAttribute("title"),
  ).toMatch(/^:.+:$/);
});

it("subscribes to the names once per message, not once per emoji", async () => {
  // The fault scenario slow-reader-bounded-memory posts messages of 1900
  // emoji: a hook per emoji made them too slow to draw (GEL-522).
  const before = emojiTitleSubscribersForTests();
  const screen = await render(
    <>
      <MessageContent content={"🟥".repeat(1900)} />
      <MessageContent content={"||🎉 🎉||"} />
    </>,
  );
  expect(screen.container.querySelectorAll(".lr-emoji")).toHaveLength(1902);
  expect(emojiTitleSubscribersForTests() - before).toBe(2);
});

it("opens a link to a page of this app in place (GEL-310)", async () => {
  const link = `${location.origin}/settings/audio#mic`;
  const root = createRootRoute({
    component: () => (
      <>
        <MessageContent content={`Schau mal: ${link}`} />
        <Outlet />
      </>
    ),
  });
  const router = createRouter({
    routeTree: root.addChildren([
      createRoute({ getParentRoute: () => root, path: "/" }),
      createRoute({
        getParentRoute: () => root,
        path: "/settings/audio",
        component: () => <main>Audio</main>,
      }),
    ]),
    history: createMemoryHistory({ initialEntries: ["/"] }),
  });
  await router.load();
  const screen = await render(<RouterProvider router={router} />);
  await userEvent.click(screen.getByRole("link", { name: link }));
  await expect.element(screen.getByText("Audio")).toBeVisible();
  expect(router.state.location.href).toBe("/settings/audio#mic");
});

it("copies coloured code from a selection as plain text", async () => {
  const code = 'const a = {\n\tb: "c", // d\n};';
  const screen = await render(
    <MessageContent content={`\`\`\`js\n${code}\n\`\`\``} />,
  );
  const block = screen.container.querySelector("code")!;
  expect(block.querySelectorAll("span").length).toBeGreaterThan(1);
  getSelection()!.selectAllChildren(block);
  expect(getSelection()!.toString()).toBe(code);
});

describe("channels and times in a message (GEL-338)", () => {
  const PLANS = "0190f7a2-0000-7000-8000-0000000000c1";
  const LOUNGE = "0190f7a2-0000-7000-8000-0000000000c2";
  const HIDDEN = "0190f7a2-0000-7000-8000-0000000000cf";

  beforeEach(() => {
    useSession.setState({
      status: "authenticated",
      user: {
        id: "u1",
        email: "ada@example.org",
        name: "Ada",
        username: "ada",
        username_chosen: true,
        avatar_url: null,
        created_at: "2026-01-01T00:00:00.000Z",
        locale: "de",
      },
    });
  });
  afterEach(() => vi.useRealTimers());

  /** A message in the app, whose client has loaded one server. */
  async function renderMessage(content: string, interactive = true) {
    const client = new QueryClient();
    const channel = (id: string, name: string, kind: string) => ({
      id,
      name,
      kind,
      server_id: "s1",
    });
    client.setQueryData(serverKeys.list("u1", scopeGeneration()), [
      { id: "s1" },
    ]);
    const setChannels = (plans: string) =>
      client.setQueryData(serverKeys.detail("u1", scopeGeneration(), "s1"), {
        id: "s1",
        channels: [
          channel(PLANS, plans, "text"),
          channel(LOUNGE, "Lounge", "voice"),
        ],
      });
    setChannels("pläne");
    const root = createRootRoute({
      component: () => (
        <>
          <MessageContent content={content} interactive={interactive} />
          <Outlet />
        </>
      ),
    });
    const router = createRouter({
      routeTree: root.addChildren([
        createRoute({ getParentRoute: () => root, path: "/" }),
        createRoute({
          getParentRoute: () => root,
          path: "/s/$serverId/c/$channelId",
        }),
      ]),
      history: createMemoryHistory({ initialEntries: ["/"] }),
    });
    await router.load();
    const screen = await render(
      <QueryClientProvider client={client}>
        <RouterProvider router={router} />
      </QueryClientProvider>,
    );
    return { screen, router, setChannels };
  }

  it("links a channel by the name it has now, and opens it", async () => {
    const { screen, router, setChannels } = await renderMessage(
      `<#${PLANS}> und <#${LOUNGE}>`,
    );
    await expect
      .element(screen.getByRole("link", { name: "pläne" }))
      .toBeVisible();
    setChannels("ideen");
    await expect
      .element(screen.getByRole("link", { name: "ideen" }))
      .toBeVisible();
    await userEvent.click(screen.getByRole("link", { name: "Lounge" }));
    await expect
      .poll(() => router.state.location.pathname)
      .toBe(`/s/s1/c/${LOUNGE}`);
  });

  it("neither names nor links a channel the reader does not see", async () => {
    const { screen } = await renderMessage(`<#${HIDDEN}>`);
    await expect.element(screen.getByText("#unbekannter Kanal")).toBeVisible();
    expect(screen.getByRole("link").elements()).toHaveLength(0);
  });

  it("is only text where the message is itself a button", async () => {
    const { screen } = await renderMessage(`<#${PLANS}> <t:0:t>`, false);
    await expect.element(screen.getByText("pläne")).toBeVisible();
    expect(screen.getByRole("link").elements()).toHaveLength(0);
    expect(screen.getByRole("button").elements()).toHaveLength(0);
  });

  const soon = new Date(2030, 10, 22, 20, 0);
  const FULL = /^Freitag, 22\. November 2030 um 20:00 \S+$/;

  it("shows the full date with its time zone on hover and on a click", async () => {
    const { screen } = await renderMessage(`<t:${soon.getTime() / 1000}:t>`);
    const time = screen.getByRole("button", { name: "20:00" });
    await expect
      .element(time)
      .toHaveAttribute("title", expect.stringMatching(FULL));
    await userEvent.click(time);
    const card = screen.getByRole("dialog", { name: "Datum und Zeitzone" });
    await expect.element(card.getByText(FULL)).toBeVisible();
  });

  it("shows it on a long press", async () => {
    const { screen } = await renderMessage(`<t:${soon.getTime() / 1000}:t>`);
    const time = screen.getByRole("button", { name: "20:00" });
    await expect.element(time).toBeVisible();
    const box = time.element().getBoundingClientRect();
    time.element().dispatchEvent(
      new PointerEvent("pointerdown", {
        pointerType: "touch",
        isPrimary: true,
        bubbles: true,
        clientX: box.left + 2,
        clientY: box.top + 2,
      }),
    );
    await expect
      .element(screen.getByRole("dialog", { name: "Datum und Zeitzone" }))
      .toBeVisible();
  });

  it("counts a relative time on while it is shown", async () => {
    vi.useFakeTimers({
      toFake: ["setInterval", "clearInterval", "Date"],
      now: new Date(2030, 10, 22, 18, 0),
    });
    const { screen } = await renderMessage(`<t:${soon.getTime() / 1000}:R>`);
    await expect.element(screen.getByText("in 2 Stunden")).toBeVisible();
    vi.advanceTimersByTime(90 * 60_000);
    await expect.element(screen.getByText("in 30 Minuten")).toBeVisible();
  });
});

it("hides a code block in a spoiler, its colours too, until the click (GEL-112)", async () => {
  await render(
    <MessageContent content={"Lösung:\n||```js\nconst a = 1;\n```||"} />,
  );
  await expect.element(page.getByText("Lösung:")).toBeVisible();
  await expect.element(page.getByText("const")).not.toBeVisible();
  await expect
    .element(page.getByRole("button", { name: "Kopieren" }))
    .not.toBeInTheDocument();
  await page.getByRole("button", { name: "Spoiler anzeigen" }).click();
  await expect.element(page.getByText("const")).toBeVisible();
  await expect
    .element(page.getByRole("button", { name: "Kopieren" }))
    .toBeVisible();
});

describe("inline code (GEL-343)", () => {
  const press = (target: Element, pointerType: string) => {
    target.dispatchEvent(
      new PointerEvent("pointerdown", { pointerType, bubbles: true }),
    );
    (target as HTMLElement).click();
  };
  let writeText: ReturnType<typeof vi.fn>;
  beforeEach(() => {
    useToasts.setState({ toasts: [] });
    writeText = vi.spyOn(navigator.clipboard, "writeText").mockResolvedValue();
  });
  afterEach(() => vi.restoreAllMocks());

  it("is copied by a finger's tap, not by a click", async () => {
    const screen = await render(<MessageContent content="Nimm `npm test`" />);
    const code = screen.getByText("npm test").element();
    press(code, "mouse");
    expect(writeText).not.toHaveBeenCalled();
    press(code, "touch");
    expect(writeText).toHaveBeenCalledExactlyOnceWith("npm test");
    await expect
      .poll(() => useToasts.getState().toasts.map((toast) => toast.message))
      .toEqual(["Kopiert"]);
  });

  it("in a spoiler is copied only once it is revealed", async () => {
    const screen = await render(<MessageContent content="||`geheim`||" />);
    // The browser gives a tap on inert content to the spoiler around it.
    const spoiler = screen.getByRole("button", { name: "Spoiler anzeigen" });
    press(spoiler.element(), "touch");
    expect(writeText).not.toHaveBeenCalled();
    press(screen.getByText("geheim").element(), "touch");
    expect(writeText).toHaveBeenCalledExactlyOnceWith("geheim");
  });
});
