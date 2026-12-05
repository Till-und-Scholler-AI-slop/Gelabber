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

  // GEL-513: on a phone a new message's pop-up runs the full width from
  // the top. It comes in under the card, so the card stays readable for
  // the pop-up's few seconds.
  it("keep a message's pop-up under them on a phone", async () => {
    await page.viewport(390, 844);
    onTestFinished(() => page.viewport(1280, 800));
    await render(
      <>
        <div className="gel-top-notices">
          <NotificationOfferView show onAccept={nothing} onDismiss={nothing} />
        </div>
        <div className="gel-message-toasts">
          <div className="ui-message-toast">Jonas</div>
        </div>
      </>,
    );
    const card = () =>
      page
        .getByRole("region", { name: "Benachrichtigungen" })
        .element()
        .getBoundingClientRect();
    const toast = () =>
      page.getByText("Jonas").element().getBoundingClientRect();
    // The stack's own box: the card slides into it.
    const stack = document
      .querySelector(".gel-top-notices")!
      .getBoundingClientRect();
    expect(stack.bottom).toBeGreaterThan(stack.top);
    await expect.poll(() => toast().top).toBe(stack.bottom + 8);
    await expect.poll(() => card().bottom).toBeLessThanOrEqual(toast().top);
  });

  it("keep a message's pop-up under the top bar on a phone without them", async () => {
    await page.viewport(390, 844);
    onTestFinished(() => page.viewport(1280, 800));
    await render(
      <>
        <div className="gel-top-notices" />
        <div className="gel-message-toasts">
          <div className="ui-message-toast">Jonas</div>
        </div>
      </>,
    );
    const header = parseFloat(
      getComputedStyle(document.documentElement).getPropertyValue(
        "--lr-header-height",
      ),
    );
    expect(header).toBeGreaterThan(0);
    await expect
      .poll(() => page.getByText("Jonas").element().getBoundingClientRect().top)
      .toBe(header + 8);
  });
});
