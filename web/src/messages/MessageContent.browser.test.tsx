// Emoji names on hover (GEL-177), with one subscription per message instead
// of one per emoji (GEL-522).
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, expect, it } from "vitest";
import { userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { setLocale } from "../i18n/locale.ts";
import {
  emojiTitleSubscribersForTests,
  resetEmojiTitlesForTests,
} from "./emojiTitles.ts";
import { MessageContent } from "./MessageContent.tsx";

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
