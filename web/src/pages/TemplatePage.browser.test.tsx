// `/template/{code}` (GEL-142): what it shows, and the server made from it.

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { AnchorHTMLAttributes } from "react";
import { beforeEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { ApiError } from "../api/client.ts";
import { useSession } from "../auth/session.ts";
import type { ServerDetail, TemplatePreview } from "../servers/types.ts";

const CODE = "k7xm2pqrstuv";
const fixture = vi.hoisted(() => ({
  previewTemplate: vi.fn(),
  createServer: vi.fn(),
  navigate: vi.fn(),
}));
vi.mock("@tanstack/react-router", () => ({
  Link: ({
    to,
    ...rest
  }: AnchorHTMLAttributes<HTMLAnchorElement> & { to: string }) => (
    <a href={to} {...rest} />
  ),
  useParams: () => ({ code: "k7xm2pqrstuv" }),
  useNavigate: () => fixture.navigate,
}));
vi.mock("../servers/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/api.ts")>()),
  previewTemplate: fixture.previewTemplate,
  createServer: fixture.createServer,
}));

import { TemplatePage } from "./TemplatePage.tsx";

const PREVIEW: TemplatePreview = {
  code: CODE,
  updated_at: "2026-12-01T10:00:00Z",
  layout: {
    roles: [
      {
        name: "Leitung",
        color: "blue",
        icon: null,
        permissions: ["manage_channels", "moderate_members"],
      },
      { name: "Spiele", color: "none", icon: null, permissions: [] },
    ],
    categories: [{ name: "Intern", seen_by: [0], talk_by: null }],
    channels: [
      {
        name: "plan",
        kind: "text",
        category: 0,
        seen_by: [0],
        talk_by: null,
      },
      {
        name: "Runde",
        kind: "voice",
        category: null,
        seen_by: null,
        talk_by: null,
      },
    ],
  },
};

beforeEach(() => {
  for (const call of Object.values(fixture)) call.mockReset();
  useSession.setState({
    status: "authenticated",
    user: { id: "u1", name: "Mira", email: "mira@example.test" } as never,
  });
  fixture.previewTemplate.mockResolvedValue(PREVIEW);
});

const show = () =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <TemplatePage />
    </QueryClientProvider>,
  );
const lines = () =>
  page
    .getByRole("listitem")
    .elements()
    .map((item) => item.textContent);

it("shows the channels, and the roles with what they may do", async () => {
  await show();
  await expect
    .element(page.getByRole("heading", { name: "Servervorlage" }))
    .toBeVisible();
  expect(lines()).toEqual([
    "Runde",
    "plan",
    "LeitungMitglieder moderieren, Kanäle verwalten",
    "Spiele",
  ]);
  await expect
    .element(
      page.getByRole("listitem").filter({ hasText: "plan" }).getByRole("img"),
    )
    .toHaveAccessibleName("Nur für bestimmte Rollen");
});

it("makes a server from the template and opens it", async () => {
  fixture.createServer.mockResolvedValue({
    id: "s9",
    name: "Neu",
    channels: [],
  } as unknown as ServerDetail);
  await show();
  await page
    .getByRole("button", { name: "Server aus dieser Vorlage erstellen" })
    .click();
  const dialog = page.getByRole("dialog", { name: "Server erstellen" });
  // The template says what it starts with.
  expect(dialog.getByRole("radio").elements()).toEqual([]);
  await dialog.getByLabelText("Name").fill("Neu");
  await dialog.getByRole("button", { name: "Erstellen", exact: true }).click();

  await expect
    .poll(() => fixture.navigate)
    .toHaveBeenCalledExactlyOnceWith({
      to: "/s/$serverId",
      params: { serverId: "s9" },
    });
  expect(fixture.createServer).toHaveBeenCalledExactlyOnceWith("Neu", CODE);
});

it("says that a dead link does not work, without a second try", async () => {
  fixture.previewTemplate.mockRejectedValue(
    new ApiError("template_invalid", 410, "gone"),
  );
  await show();
  await expect
    .element(page.getByRole("alert"))
    .toHaveTextContent("Dieser Vorlagenlink funktioniert nicht.");
  await expect
    .element(page.getByRole("link", { name: "Zu deinen Servern" }))
    .toBeVisible();
  expect(page.getByRole("button").elements()).toEqual([]);
});
