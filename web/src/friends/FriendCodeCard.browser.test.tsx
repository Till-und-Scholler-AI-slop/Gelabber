// GEL-285: the friend code card shares the code as a link, a QR code of
// that link and, on phones, through the share sheet.

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { QrCode } from "../components/QrCode.tsx";
import { copyText, share } from "../servers/clipboard.ts";

vi.mock("../servers/clipboard.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/clipboard.ts")>()),
  copyText: vi.fn(async () => true),
  share: vi.fn(async () => true),
}));

vi.mock("./queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./queries.ts")>()),
  useFriendCode: () => ({ data: { code: "K7QX-M2PD" } }),
}));

import { FriendCodeCard } from "./FriendCodeCard.tsx";

const link = `${location.origin}/friend/K7QX-M2PD`;

async function renderCard() {
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <FriendCodeCard />
    </QueryClientProvider>,
  );
  await expect.element(page.getByText("K7QX-M2PD")).toBeVisible();
}

beforeEach(async () => {
  vi.mocked(copyText).mockClear();
  vi.mocked(share).mockClear();
  await page.viewport(1280, 800);
});
/** `navigator.share` as this browser would have it, or not at all. */
function shareSheet(present: boolean) {
  Object.defineProperty(navigator, "share", {
    value: present ? () => Promise.resolve() : undefined,
    configurable: true,
  });
}

afterEach(() => {
  // Own property only: the prototype's share stays as it was.
  Reflect.deleteProperty(navigator, "share");
});

describe("the friend code card", () => {
  it("copies the code, and the link that fills it in", async () => {
    await renderCard();
    await page.getByRole("button", { name: "Kopieren", exact: true }).click();
    await page.getByRole("button", { name: "Link kopieren" }).click();
    expect(vi.mocked(copyText).mock.calls).toEqual([["K7QX-M2PD"], [link]]);
  });

  it("shows the link as a QR code on request", async () => {
    await renderCard();
    expect(
      page.getByRole("img", { name: /^QR-Code mit dem Link/ }).query(),
    ).toBeNull();
    const toggle = page.getByRole("button", { name: "QR-Code" });
    await expect.element(toggle).toHaveAttribute("aria-expanded", "false");
    await toggle.click();
    await expect.element(toggle).toHaveAttribute("aria-expanded", "true");
    const shown = page.getByRole("img", { name: /^QR-Code mit dem Link/ });
    await expect.element(shown).toBeVisible();
    // It holds the link, nothing else.
    const expected = new DOMParser().parseFromString(
      renderToStaticMarkup(<QrCode text={link} label="" />),
      "text/html",
    );
    expect(shown.element().querySelector("path")?.getAttribute("d")).toBe(
      expected.querySelector("path")?.getAttribute("d"),
    );
    await expect.element(page.getByText(link)).toBeVisible();
  });

  it("says that a new code makes old links and QR codes useless", async () => {
    await renderCard();
    await expect
      .element(
        page.getByText(
          "Ein neuer Code macht alte Links und QR-Codes ungültig.",
        ),
      )
      .toBeVisible();
  });

  it("offers the share sheet on a phone that has one", async () => {
    shareSheet(true);
    await page.viewport(390, 844);
    await renderCard();
    await page.getByRole("button", { name: "Teilen" }).click();
    expect(vi.mocked(share).mock.calls).toEqual([
      [{ title: "Mein Freundescode", url: link }],
    ]);
  });

  it("offers no share sheet on a wide screen", async () => {
    shareSheet(true);
    await renderCard();
    expect(page.getByRole("button", { name: "Teilen" }).query()).toBeNull();
  });

  it("offers no share sheet on a phone without one", async () => {
    shareSheet(false);
    await page.viewport(390, 844);
    await renderCard();
    expect(page.getByRole("button", { name: "Teilen" }).query()).toBeNull();
  });
});
