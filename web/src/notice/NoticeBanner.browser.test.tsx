import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { setLocale } from "../i18n/locale.ts";
import { CLOSED_NOTICE_KEY, type Notice } from "./notice.ts";
import { noticeKeys } from "./queries.ts";

const fixture = vi.hoisted(() => ({ notice: null as Notice | null }));
vi.mock("../auth/scope.ts", async (original) => ({
  ...(await original<typeof import("../auth/scope.ts")>()),
  useUserId: () => "ada",
}));
vi.mock("./notice.ts", async (original) => ({
  ...(await original<typeof import("./notice.ts")>()),
  getNotice: async () => fixture.notice,
}));

import { NoticeBanner } from "./NoticeBanner.tsx";

const notice = (overrides: Partial<Notice> = {}): Notice => ({
  id: "n1",
  kind: "maintenance",
  text_de: "Wir spielen ein Update ein.\nDanach geht es weiter.",
  text_en: "We are installing an update.",
  starts_at: new Date(2026, 11, 14, 22, 0).toISOString(),
  ends_at: new Date(2099, 11, 14, 23, 30).toISOString(),
  published_at: "2026-12-12T09:00:00Z",
  ...overrides,
});

async function show(value: Notice | null) {
  fixture.notice = value;
  const client = new QueryClient();
  const screen = await render(
    <QueryClientProvider client={client}>
      <NoticeBanner />
    </QueryClientProvider>,
  );
  // Once the notice is in, the banner shows it or shows nothing.
  await vi.waitFor(() =>
    expect(client.getQueryState(noticeKeys.active("ada", 0))?.status).toBe(
      "success",
    ),
  );
  return screen;
}

const banner = () => page.getByRole("region");
const close = () => page.getByRole("button", { name: "Hinweis schließen" });

beforeEach(() => localStorage.removeItem(CLOSED_NOTICE_KEY));
afterEach(() => {
  localStorage.removeItem(CLOSED_NOTICE_KEY);
  setLocale("de", { persist: false });
});

describe("the operators' notice", () => {
  it("shows the text in the viewer's language, as plain text", async () => {
    await show(
      notice({
        kind: "outage",
        starts_at: null,
        text_en: "<b>Down</b> for now",
      }),
    );
    await expect.element(banner()).toHaveAccessibleName("Störung");
    await expect
      .element(banner().getByText(/^Wir spielen ein Update ein\./))
      .toBeInTheDocument();
    setLocale("en", { persist: false });
    await expect.element(banner()).toHaveAccessibleName("Outage");
    // Markup in a text stays text.
    await expect
      .element(banner().getByText("<b>Down</b> for now"))
      .toBeInTheDocument();
    expect(banner().element().querySelector("b")).toBeNull();
  });

  it("titles a scheduled maintenance with its time", async () => {
    await show(
      notice({
        starts_at: new Date(2026, 11, 14, 22, 0).toISOString(),
        ends_at: new Date(2099, 11, 15, 2, 0).toISOString(),
      }),
    );
    await expect
      .element(banner())
      .toHaveAccessibleName(
        "Geplante Wartung vom 14.12.2026, 22:00 bis 15.12.2099, 02:00",
      );
  });

  it("stays closed once closed, until another notice comes", async () => {
    const first = await show(notice());
    await expect.element(banner()).toBeInTheDocument();
    await userEvent.click(close());
    await expect.element(banner()).not.toBeInTheDocument();
    expect(localStorage.getItem(CLOSED_NOTICE_KEY)).toBe("n1");
    await first.unmount();

    // The same notice after a reload: still closed.
    const again = await show(notice());
    expect(banner().query()).toBeNull();
    await again.unmount();

    // An operator changed it: a new id, shown again.
    await show(notice({ id: "n2", text_de: "Neuer Termin." }));
    await expect.element(banner().getByText("Neuer Termin.")).toBeVisible();
  });

  it("shows nothing without a notice", async () => {
    await show(null);
    expect(banner().query()).toBeNull();
    expect(close().query()).toBeNull();
  });
});
