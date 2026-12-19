import { afterEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useInterfacePreferences } from "../interface/preferences.ts";
import { ChatSettings } from "./ChatSettings.tsx";

vi.mock("../components/TypingStyleSetting.tsx", () => ({
  TypingStyleSetting: () => null,
}));

vi.mock("../components/emojiSupport.ts", () => ({
  useMissingEmoji: () => new Set(),
}));

afterEach(() =>
  useInterfacePreferences
    .getState()
    .patch({ emoticons: false, defaultReaction: "👍", spoilers: "click" }),
);

// GEL-344.
it("converts emoticons only once switched on, and keeps that on the device", async () => {
  await render(<ChatSettings />);
  const convert = page.getByRole("switch", {
    name: /^Emoticons wie :\) in Emojis umwandeln/,
  });
  await expect.element(convert).not.toBeChecked();
  await userEvent.click(convert);
  await expect.element(convert).toBeChecked();
  expect(JSON.parse(localStorage.getItem("gelabber.interface")!)).toMatchObject(
    { emoticons: true },
  );
});

it("changes what a double tap reacts with, and keeps that on the device (GEL-100)", async () => {
  await render(<ChatSettings />);
  const button = (emoji: string) =>
    page.getByRole("button", { name: `Standardreaktion ändern: ${emoji}` });
  await userEvent.click(button("👍"));
  const picker = page.getByRole("dialog", { name: "Standardreaktion" });
  const search = picker.getByRole("searchbox", { name: "Emoji suchen" });
  await search.fill("Konfettibombe");
  await userEvent.click(
    picker.getByRole("button", { name: "Konfettibombe", exact: true }),
  );
  await expect.element(picker).not.toBeInTheDocument();
  await expect.element(button("🎉")).toBeVisible();
  expect(JSON.parse(localStorage.getItem("gelabber.interface")!)).toMatchObject(
    { defaultReaction: "🎉" },
  );
});

it("keeps when spoilers show on the device (GEL-112)", async () => {
  await render(<ChatSettings />);
  const choice = (name: string) => page.getByRole("radio", { name });
  await expect.element(choice("Beim Anklicken")).toBeChecked();
  await userEvent.click(choice("Immer"));
  await expect.element(choice("Immer")).toBeChecked();
  expect(JSON.parse(localStorage.getItem("gelabber.interface")!)).toMatchObject(
    { spoilers: "always" },
  );
});
