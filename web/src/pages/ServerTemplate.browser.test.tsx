// "Vorlagen" (GEL-142): what the owner reads before a link is made or
// synced, and what each button does.

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { ApiError } from "../api/client.ts";
import { useSession } from "../auth/session.ts";
import { ConfirmHost } from "../components/ConfirmHost.tsx";
import type { Layout, OwnTemplate, TemplateLink } from "../servers/types.ts";

const api = vi.hoisted(() => ({
  getTemplate: vi.fn(),
  createTemplate: vi.fn(),
  syncTemplate: vi.fn(),
  deleteTemplate: vi.fn(),
}));
vi.mock("../servers/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/api.ts")>()),
  ...api,
}));

import { TemplatePanel } from "./ServerTemplate.tsx";

const channel = (name: string, seen_by: number[] | null) => ({
  name,
  kind: "text" as const,
  category: null,
  seen_by,
  talk_by: null,
});
const layout = (...channels: Layout["channels"]): Layout => ({
  roles: [{ name: "Leitung", color: "none", icon: null, permissions: [] }],
  categories: [],
  channels,
});
const LINK: TemplateLink = {
  code: "k7xm2pqrstuv",
  created_at: "2026-12-01T10:00:00Z",
  updated_at: "2026-12-01T10:00:00Z",
};

beforeEach(() => {
  for (const call of Object.values(api)) call.mockReset();
  useSession.setState({
    status: "authenticated",
    user: { id: "u1", name: "Mira", email: "mira@example.test" } as never,
  });
});

const show = (own: OwnTemplate) => {
  api.getTemplate.mockResolvedValue(own);
  return render(
    <QueryClientProvider client={new QueryClient()}>
      <TemplatePanel serverId="s1" />
      <ConfirmHost />
    </QueryClientProvider>,
  );
};
const button = (name: string) =>
  page.getByRole("button", { name, exact: true });
const dialog = page.getByRole("dialog");
const link = page.getByRole("textbox", { name: "Vorlagenlink" });
const warned = dialog.getByRole("list", {
  name: "Der Link verrät auch diese eingeschränkten Kanäle:",
});

it("names every limited channel before it makes the link", async () => {
  api.createTemplate.mockResolvedValue(LINK);
  const template = null;
  await show({ template, layout: layout(channel("allgemein", null)) });
  await expect.element(button("Vorlagenlink erstellen")).toBeVisible();
  // Added while the page was open: the dialog reads the server again.
  api.getTemplate.mockResolvedValue({
    template,
    layout: layout(
      channel("allgemein", null),
      channel("leitung", [0]),
      channel("nur-ich", []),
    ),
  });
  await button("Vorlagenlink erstellen").click();
  await expect.element(warned).toBeVisible();
  expect(
    warned
      .getByRole("listitem")
      .elements()
      .map((item) => item.textContent),
  ).toEqual(["leitung", "nur-ich"]);
  expect(api.createTemplate).not.toHaveBeenCalled();

  await dialog.getByRole("button", { name: "Vorlagenlink erstellen" }).click();
  await expect
    .element(link)
    .toHaveValue(`${location.origin}/template/k7xm2pqrstuv`);
  await expect.element(page.getByText("Vorlagenlink erstellt.")).toBeVisible();
  expect(api.createTemplate).toHaveBeenCalledExactlyOnceWith("s1");
});

it("syncs through the same dialog, and says when the server is too large", async () => {
  await show({ template: LINK, layout: layout(channel("allgemein", null)) });
  api.syncTemplate.mockRejectedValueOnce(
    new ApiError("validation_failed", 422, "invalid", { template: "too_many" }),
  );
  await button("Abgleichen").click();
  const sync = dialog.getByRole("button", { name: "Abgleichen" });
  await expect.element(sync).toBeVisible();
  await expect.element(warned).not.toBeInTheDocument();
  await sync.click();
  await expect
    .element(dialog.getByRole("alert"))
    .toHaveTextContent(
      "Der Server hat zu viele Kanäle und Kategorien für eine Vorlage, höchstens 500 gehen.",
    );

  api.syncTemplate.mockResolvedValue({
    ...LINK,
    updated_at: "2026-12-05T10:00:00Z",
  });
  await sync.click();
  await expect.element(page.getByText(/^Stand vom .*5\..*2026/)).toBeVisible();
  await expect.element(dialog).not.toBeInTheDocument();
});

it("deletes the link once that is confirmed", async () => {
  api.deleteTemplate.mockResolvedValue(null);
  await show({ template: LINK, layout: layout() });
  await button("Weitere Aktionen für Vorlagenlink").click();
  await page.getByRole("menuitem", { name: "Löschen" }).click();
  expect(api.deleteTemplate).not.toHaveBeenCalled();
  await page
    .getByRole("alertdialog")
    .getByRole("button", { name: "Löschen" })
    .click();
  await expect.element(button("Vorlagenlink erstellen")).toBeVisible();
  await expect.element(link).not.toBeInTheDocument();
  expect(api.deleteTemplate).toHaveBeenCalledExactlyOnceWith("s1");
});
