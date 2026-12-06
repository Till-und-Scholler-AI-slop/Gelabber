// Emoji names on hover (GEL-177), with one subscription per message instead
// of one per emoji (GEL-522).
import { afterEach, expect, it } from "vitest";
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
