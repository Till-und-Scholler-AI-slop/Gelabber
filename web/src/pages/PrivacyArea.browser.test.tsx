// Einstellungen → Datenschutz lists the trusted domains (GEL-161).
import { beforeEach, expect, it } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { trustDomain, useTrustedDomains } from "../messages/externalLinks.tsx";
import { PrivacyArea } from "./PrivacyArea.tsx";

const STORAGE_KEY = "gelabber.trustedDomains";
const empty =
  "Noch keine. Im Dialog vor einem Link kannst du einer Domain vertrauen.";

beforeEach(() => {
  localStorage.removeItem(STORAGE_KEY);
  useTrustedDomains.setState({ domains: [] });
});

it("lists a domain as soon as it is trusted, and removes it", async () => {
  await render(<PrivacyArea />);
  await expect.element(page.getByText(empty)).toBeVisible();

  trustDomain("zeitung.example");
  trustDomain("blog.example");
  const listed = () =>
    page
      .getByRole("listitem")
      .elements()
      .map((row) => row.firstElementChild?.textContent);
  await expect.poll(listed).toEqual(["blog.example", "zeitung.example"]);

  await userEvent.click(
    page.getByRole("button", { name: "Entfernen" }).first(),
  );
  await expect.poll(listed).toEqual(["zeitung.example"]);
  expect(JSON.parse(localStorage.getItem(STORAGE_KEY)!)).toEqual([
    "zeitung.example",
  ]);
});
