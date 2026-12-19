import { afterEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useInterfacePreferences } from "../interface/preferences.ts";
import { ChatSettings } from "./ChatSettings.tsx";

vi.mock("../components/TypingStyleSetting.tsx", () => ({
  TypingStyleSetting: () => null,
}));

afterEach(() => useInterfacePreferences.getState().patch({ emoticons: false }));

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
