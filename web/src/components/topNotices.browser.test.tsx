import { describe, expect, it } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { NotificationOfferView } from "./NotificationOffer.tsx";
import { VersionNoticeView } from "./VersionNotice.tsx";
import "../index.css";
import "./topNotices.css";

const nothing = () => {};

/** The notices as AppShell stacks them, with the version pill up or not. */
async function stack(versionUp: boolean) {
  await render(
    <div className="gel-top-notices">
      <VersionNoticeView show={versionUp} inCall={false} onReload={nothing} />
      <NotificationOfferView show onAccept={nothing} onDismiss={nothing} />
    </div>,
  );
  // Where the card's top settles once it has slid in.
  const offer = () =>
    page
      .getByRole("region", { name: "Benachrichtigungen" })
      .element()
      .getBoundingClientRect().top;
  const header = parseFloat(
    getComputedStyle(document.documentElement).getPropertyValue(
      "--lr-header-height",
    ),
  );
  return { offer, header };
}

// GEL-201 design pass: the offer sits right under what is up above it, not
// in a fixed slot under the empty places of the pills.
describe("the notices under the top bar", () => {
  it("put the offer right under the top bar when no pill is up", async () => {
    const { offer, header } = await stack(false);
    expect(header).toBeGreaterThan(0);
    await expect.poll(offer).toBe(header + 8);
  });

  it("put the offer right under the version pill when it is up", async () => {
    const { offer } = await stack(true);
    const pill = page
      .getByRole("button", { name: "Neu laden" })
      .element()
      .closest("p")!
      .getBoundingClientRect();
    expect(pill.top).toBeGreaterThan(0);
    await expect.poll(offer).toBe(pill.bottom + 8);
  });
});
