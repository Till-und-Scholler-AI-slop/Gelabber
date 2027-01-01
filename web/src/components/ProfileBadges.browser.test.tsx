// The badges of a profile card (GEL-106): what one says on hover and focus.
import { afterEach, expect, it } from "vitest";
import { page, userEvent } from "vitest/browser";
import { cleanup, render } from "vitest-browser-react";

import "./ui/ui.css";
import { ProfileBadges } from "./ProfileBadges.tsx";

afterEach(() => cleanup());

const tooltip = () =>
  [...document.querySelectorAll(".ui-tooltip > *")].map((e) => e.textContent);

it("says what a badge means on hover and on keyboard focus", async () => {
  await render(
    <ProfileBadges badges={[{ kind: "owner" }, { kind: "age", years: 5 }]} />,
  );
  await userEvent.hover(page.getByRole("img", { name: /^Server-Inhaber/ }));
  await expect
    .poll(tooltip)
    .toEqual(["Server-Inhaber", "Inhaber dieses Servers."]);

  await userEvent.tab();
  await userEvent.tab();
  await expect
    .element(page.getByRole("img", { name: /^5 Jahre dabei/ }))
    .toHaveFocus();
  await expect
    .poll(tooltip)
    .toEqual(["5 Jahre dabei", "Das Konto ist mindestens 5 Jahre alt."]);
});
