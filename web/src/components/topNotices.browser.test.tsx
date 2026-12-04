import { describe, expect, it, onTestFinished } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { NotificationOfferView } from "./NotificationOffer.tsx";
import { VersionNoticeView } from "./VersionNotice.tsx";
import "../index.css";
import "./topNotices.css";
import "./ui/ui.css";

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
      .closest(".gel-version__pill")!
      .getBoundingClientRect();
    expect(pill.top).toBeGreaterThan(0);
    await expect.poll(offer).toBe(pill.bottom + 8);
  });

  // A pop-up of a new message overlaps the card where the window is narrow
  // (on a phone it runs full width from the top): it shows over the card
  // for its few seconds, the card stays.
  it("leave a message's pop-up over them on a phone", async () => {
    await page.viewport(390, 844);
    onTestFinished(() => page.viewport(1280, 800));
    await render(
      <>
        <div className="gel-top-notices">
          <NotificationOfferView show onAccept={nothing} onDismiss={nothing} />
        </div>
        <div className="gel-message-toasts">
          <div className="ui-message-toast" style={{ minHeight: 400 }}>
            Jonas
          </div>
        </div>
      </>,
    );
    const card = page
      .getByRole("region", { name: "Benachrichtigungen" })
      .element()
      .getBoundingClientRect();
    const toast = page.getByText("Jonas").element();
    const box = toast.getBoundingClientRect();
    const x = Math.max(card.left, box.left) + 4;
    const y = Math.max(card.top, box.top) + 4;
    expect(x < Math.min(card.right, box.right)).toBe(true);
    expect(y < Math.min(card.bottom, box.bottom)).toBe(true);
    expect(toast.contains(document.elementFromPoint(x, y))).toBe(true);
  });
});
