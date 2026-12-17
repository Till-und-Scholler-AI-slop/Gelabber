import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import type { Notice } from "../../notice/notice.ts";

type Request = { method: string; path: string; body: unknown };

const fixture = vi.hoisted(() => ({
  notice: null as Notice | null,
  refresh: vi.fn(),
  confirm: vi.fn(async () => true),
  requests: [] as Request[],
  /** What the server answers; set before each test. */
  answer: null as unknown as (request: Request) => Response,
}));
vi.mock("../../notice/queries.ts", () => ({
  useNotice: () => ({ data: fixture.notice, isError: false }),
  useNoticeRefresh: () => fixture.refresh,
}));
vi.mock("../queries.ts", () => ({
  useOperatorOverview: () => ({ data: undefined }),
}));
vi.mock("../../components/confirm.ts", () => ({
  confirmAction: fixture.confirm,
}));

import { NoticePage } from "./NoticePage.tsx";

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });

const notice = (overrides: Partial<Notice> = {}): Notice => ({
  id: "n1",
  kind: "outage",
  text_de: "Sprachkanäle sind gestört.",
  text_en: "Voice channels are down.",
  starts_at: null,
  ends_at: null,
  published_at: new Date().toISOString(),
  ...overrides,
});

beforeEach(() => {
  fixture.notice = null;
  fixture.requests = [];
  fixture.answer = () => new Response(null, { status: 204 });
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init: RequestInit = {}) => {
      const request = {
        method: init.method ?? "GET",
        path: new URL(String(input), location.origin).pathname,
        body: typeof init.body === "string" ? JSON.parse(init.body) : null,
      };
      fixture.requests.push(request);
      return fixture.answer(request);
    }),
  );
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.clearAllMocks();
});

const textDe = () => page.getByLabelText("Text auf Deutsch");
const textEn = () => page.getByLabelText("Text auf Englisch");
const publish = () => page.getByRole("button", { name: "Veröffentlichen" });

describe("Hinweis page", () => {
  it("publishes a notice in both languages with its times", async () => {
    fixture.answer = (request) =>
      json({ ...notice(), id: "n2", ...(request.body as object) });
    await render(<NoticePage />);
    await expect
      .element(page.getByText("Gerade ist kein Hinweis veröffentlicht."))
      .toBeVisible();
    await userEvent.click(page.getByRole("radio", { name: "Wartung" }));
    await userEvent.fill(textDe(), "  Update am Abend.  ");
    await userEvent.fill(textEn(), "Update tonight.");
    await userEvent.fill(
      page.getByLabelText("Beginn (optional)"),
      "2099-12-14T22:00",
    );
    await userEvent.fill(
      page.getByLabelText("Ende (optional)"),
      "2099-12-14T23:30",
    );
    await userEvent.click(publish());
    await vi.waitFor(() => expect(fixture.refresh).toHaveBeenCalled());
    expect(fixture.requests).toEqual([
      {
        method: "PUT",
        path: "/api/operator/notice",
        body: {
          kind: "maintenance",
          text_de: "Update am Abend.",
          text_en: "Update tonight.",
          starts_at: new Date(2099, 11, 14, 22, 0).toISOString(),
          ends_at: new Date(2099, 11, 14, 23, 30).toISOString(),
        },
      },
    ]);
  });

  it("asks for both texts before it sends anything", async () => {
    await render(<NoticePage />);
    await userEvent.fill(textEn(), "Only English.");
    await userEvent.click(publish());
    await expect.element(textDe()).toHaveAttribute("aria-invalid", "true");
    await expect
      .element(textDe())
      .toHaveAccessibleDescription("Bitte einen Text eingeben.");
    await expect.element(textEn()).not.toHaveAttribute("aria-invalid", "true");
    expect(fixture.requests).toEqual([]);
  });

  it("shows the server's field errors under their fields", async () => {
    fixture.answer = () =>
      json(
        {
          error: "validation_failed",
          message: "Validation failed",
          fields: { ends_at: "invalid" },
        },
        422,
      );
    await render(<NoticePage />);
    await userEvent.fill(textDe(), "Wartung.");
    await userEvent.fill(textEn(), "Maintenance.");
    await userEvent.click(publish());
    const ends = page.getByLabelText("Ende (optional)");
    await expect.element(ends).toHaveAttribute("aria-invalid", "true");
    await expect
      .element(ends)
      .toHaveAccessibleDescription(
        "Das Ende muss in der Zukunft und nach dem Beginn liegen.",
      );
    expect(fixture.requests.map((request) => request.method)).toEqual(["PUT"]);
  });

  it("shows the active notice, starts the form from it and removes it after asking", async () => {
    fixture.notice = notice();
    await render(<NoticePage />);
    await expect
      .element(
        page
          .getByRole("region", { name: "Aktueller Hinweis" })
          .getByText("Voice channels are down."),
      )
      .toBeVisible();
    await expect.element(textDe()).toHaveValue("Sprachkanäle sind gestört.");
    await expect
      .element(page.getByRole("radio", { name: "Störung" }))
      .toBeChecked();
    await userEvent.click(page.getByRole("button", { name: "Entfernen" }));
    expect(fixture.confirm).toHaveBeenCalledWith(
      expect.objectContaining({ title: "Hinweis entfernen?" }),
    );
    await vi.waitFor(() => expect(fixture.refresh).toHaveBeenCalled());
    expect(fixture.requests).toEqual([
      { method: "DELETE", path: "/api/operator/notice", body: null },
    ]);
  });

  it("sends nothing when the removal is not confirmed", async () => {
    fixture.notice = notice();
    fixture.confirm.mockImplementationOnce(async () => false);
    await render(<NoticePage />);
    await userEvent.click(page.getByRole("button", { name: "Entfernen" }));
    await vi.waitFor(() => expect(fixture.confirm).toHaveBeenCalled());
    expect(fixture.requests).toEqual([]);
  });
});
