import { describe, expect, it, onTestFinished } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { NotificationOfferView } from "./NotificationOffer.tsx";
import { useOfferAtBottom } from "./offerPlacement.ts";
import { ToastRegions } from "./Toasts.tsx";
import { VersionNoticeView } from "./VersionNotice.tsx";
import "../index.css";
import "./chat.css";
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

  // GEL-514 (F22): on a phone the offer sits at the bottom, in thumb
  // reach: with the toasts over the composer, clear of it and of a new
  // message's pop-up, which runs the full width from the top there.
  it("leave the offer to the bottom on a phone, over the composer", async () => {
    await page.viewport(390, 844);
    onTestFinished(() => page.viewport(1280, 800));
    await render(
      <div className="app-shell app-shell-workspace">
        <div className="gel-top-notices" />
        <main
          style={{ display: "flex", flexDirection: "column", height: "100vh" }}
        >
          <div style={{ flex: 1 }} />
          <div className="lr-toast-space" data-testid="room" />
          <form
            className="lr-composer"
            data-testid="composer"
            style={{ flex: "none", height: 60 }}
          />
        </main>
        <ToastRegions toasts={[]}>
          <NotificationOfferView show onAccept={nothing} onDismiss={nothing} />
        </ToastRegions>
        <div className="gel-message-toasts">
          <div className="ui-message-toast">Jonas</div>
        </div>
      </div>,
    );
    const card = () =>
      page
        .getByRole("region", { name: "Benachrichtigungen" })
        .element()
        .getBoundingClientRect();
    const composer = () =>
      page.getByTestId("composer").element().getBoundingClientRect();
    const toast = () =>
      page.getByText("Jonas").element().getBoundingClientRect();
    // 12px over the composer, once it has slid in.
    await expect.poll(() => card().bottom).toBe(composer().top - 12);
    expect(card().top).toBeGreaterThan(844 / 2);
    // The buttons in thumb reach, in the card.
    const accept = page
      .getByRole("button", { name: "Einschalten" })
      .element()
      .getBoundingClientRect();
    expect(accept.bottom).toBeLessThanOrEqual(card().bottom);
    expect(toast().bottom).toBeLessThanOrEqual(card().top);
    // The message list makes room for it, as for a toast.
    await expect
      .poll(
        () => page.getByTestId("room").element().getBoundingClientRect().height,
      )
      .toBeGreaterThanOrEqual(card().height);
  });

  it("place the offer at the bottom on a phone and under the top bar wider", async () => {
    const Probe = () => <p>{useOfferAtBottom() ? "unten" : "oben"}</p>;
    await page.viewport(390, 844);
    onTestFinished(() => page.viewport(1280, 800));
    const screen = await render(<Probe />);
    await expect.element(screen.getByText("unten")).toBeVisible();
    await page.viewport(1280, 800);
    await expect.element(screen.getByText("oben")).toBeVisible();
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
