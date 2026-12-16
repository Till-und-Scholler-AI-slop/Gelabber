import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

type Request = { method: string; path: string; body: unknown };

const fixture = vi.hoisted(() => ({
  notify: vi.fn(),
  requests: [] as Request[],
  /** What the server answers; set before each test. */
  answer: null as unknown as (request: Request) => Response,
}));
vi.mock("../components/toasts.ts", () => ({
  notify: fixture.notify,
  notifyError: vi.fn(),
}));

import { ReasonDialog } from "./parts.tsx";
import { blockRequest } from "./serverActions.tsx";

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });

beforeEach(() => {
  fixture.requests = [];
  fixture.answer = () => json({});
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

/** A local time next year, as the `datetime-local` field takes it. */
const nextYear = `${new Date().getFullYear() + 1}-01-31T12:00`;

async function blockDialog() {
  const onClose = vi.fn();
  await render(
    <ReasonDialog
      request={blockRequest(
        { id: "s1", name: "Abend", directory: "listed", blocked: false },
        vi.fn(),
      )}
      onClose={onClose}
    />,
  );
  const dialog = page.getByRole("dialog", { name: "Abend sperren?" });
  return {
    dialog,
    reason: dialog.getByLabelText("Grund"),
    until: dialog.getByLabelText("Endet am (optional)"),
    submit: dialog.getByRole("button", { name: "Server sperren" }),
    onClose,
  };
}

// GEL-176: the person affected reads the reason, and the measure may end on
// its own.
describe("the block dialog", () => {
  it("says who reads the reason, and refuses to block without one", async () => {
    const { reason, submit } = await blockDialog();
    await expect
      .element(reason)
      .toHaveAccessibleDescription(
        "Die betroffene Person sieht diesen Grund und bekommt ihn per E-Mail.",
      );
    await userEvent.fill(reason, "   ");
    await userEvent.click(submit);
    await expect
      .element(reason)
      .toHaveAccessibleDescription(/Ein Grund ist nötig\./);
    expect(fixture.requests).toEqual([]);
  });

  it("sends the reason and the end as UTC", async () => {
    const { reason, until, submit, onClose } = await blockDialog();
    await userEvent.fill(reason, " Spam-Links ");
    await userEvent.fill(until, nextYear);
    await userEvent.click(submit);
    await vi.waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(fixture.requests).toEqual([
      {
        method: "POST",
        path: "/api/operator/servers/s1/block",
        body: {
          reason: "Spam-Links",
          until: new Date(nextYear).toISOString(),
        },
      },
    ]);
    expect(fixture.notify).toHaveBeenCalledWith("Abend ist gesperrt.");
  });

  // GEL-191: the notice may also go to the app as an official message.
  it("sends the notice as an official message only when asked to", async () => {
    const { dialog, reason, submit, onClose } = await blockDialog();
    const official = dialog.getByRole("checkbox", {
      name: "Auch als offizielle Nachricht in der App senden",
    });
    await expect.element(official).not.toBeChecked();
    await userEvent.fill(reason, "Spam-Links");
    await userEvent.click(official);
    await userEvent.click(submit);
    await vi.waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(fixture.requests.map((request) => request.body)).toEqual([
      { reason: "Spam-Links", until: null, message: true },
    ]);
  });

  it("sends no end when none is set", async () => {
    const { reason, submit, onClose } = await blockDialog();
    await userEvent.fill(reason, "Spam-Links");
    await userEvent.click(submit);
    await vi.waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(fixture.requests.map((request) => request.body)).toEqual([
      { reason: "Spam-Links", until: null },
    ]);
  });

  it("refuses an end that has passed", async () => {
    const { reason, until, submit } = await blockDialog();
    await userEvent.fill(reason, "Spam-Links");
    await userEvent.fill(until, "2020-01-31T12:00");
    await userEvent.click(submit);
    await expect
      .element(until)
      .toHaveAccessibleDescription("Das Ende muss in der Zukunft liegen.");
    expect(fixture.requests).toEqual([]);
  });

  it("shows the API's refusal of the end at the field", async () => {
    fixture.answer = () =>
      json(
        {
          error: "validation_failed",
          message: "",
          fields: { until: "invalid" },
        },
        422,
      );
    const { reason, until, submit, onClose } = await blockDialog();
    await userEvent.fill(reason, "Spam-Links");
    await userEvent.fill(until, nextYear);
    await userEvent.click(submit);
    await expect
      .element(until)
      .toHaveAccessibleDescription("Kein gültiger Zeitpunkt.");
    expect(onClose).not.toHaveBeenCalled();
  });
});
