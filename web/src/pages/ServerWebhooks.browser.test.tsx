import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const sent = vi.hoisted(() => ({ api: vi.fn(), copy: vi.fn() }));
vi.mock("../api/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../api/client.ts")>()),
  api: sent.api,
}));
vi.mock("../servers/clipboard.ts", () => ({ copyText: sent.copy }));

import { ApiError } from "../api/client.ts";
import { useSession } from "../auth/store.ts";
import { ConfirmHost } from "../components/ConfirmHost.tsx";
import { Toasts } from "../components/Toasts.tsx";
import type { ServerDetail, Webhook } from "../servers/types.ts";
import { WebhookList } from "./ServerWebhooks.tsx";

const TOKEN = "gB7kq0Yp3vR9sT1uW5xZ2aC4dE6fG8hJ0kL2mN4pQ6r";
const ADDRESS = `${window.location.origin}/api/webhooks/w1/${TOKEN}`;

const webhook = (id: string, name: string, channel_id = "news"): Webhook => ({
  id,
  channel_id,
  name,
  avatar_url: null,
  allow_mentions: false,
  token_end: "pQ6r",
  created_by: { id: "u1", name: "Ada" },
  created_at: "2026-12-19T10:00:00Z",
});

const server = {
  id: "s1",
  name: "Filmclub",
  channels: [
    { id: "allgemein", name: "allgemein", kind: "text" },
    { id: "news", name: "news", kind: "text" },
    { id: "lounge", name: "Lounge", kind: "voice" },
  ],
} as unknown as ServerDetail;

/** The server's answers, over the webhooks it holds. */
let webhooks: Webhook[];
beforeEach(() => {
  webhooks = [];
  sent.copy.mockReset().mockResolvedValue(true);
  sent.api.mockReset().mockImplementation(async (path, options = {}) => {
    const { method = "GET", body } = options;
    if (method === "GET") return [...webhooks];
    if (path.endsWith("/webhooks")) {
      const made = webhook("w1", body.name, path.split("/")[2]);
      webhooks = [...webhooks, made];
      return { ...made, token: TOKEN };
    }
    if (path.endsWith("/token")) return { ...webhooks[0], token: TOKEN };
    if (method === "PATCH") {
      webhooks = webhooks.map((one) => ({ ...one, ...body }));
      return webhooks[0];
    }
    if (method === "DELETE") webhooks = [];
    return null;
  });
  useSession.setState({
    status: "authenticated",
    user: {
      id: "u1",
      email: "ada@example.com",
      name: "Ada",
      username: "ada",
      username_chosen: true,
      avatar_url: null,
      created_at: "2026-01-01T00:00:00.000Z",
      locale: "de",
    },
  });
});

const show = () =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <WebhookList server={server} />
      <ConfirmHost />
      <Toasts />
    </QueryClientProvider>,
  );

const button = (name: string) =>
  page.getByRole("button", { name, exact: true });

describe("the webhooks of a server (GEL-337)", () => {
  it("creates one for a text channel and shows its address this once", async () => {
    await show();
    await expect
      .element(page.getByText("Dieser Server hat noch keine Webhooks."))
      .toBeVisible();
    await button("Webhook erstellen").click();
    const dialog = page.getByRole("dialog", { name: "Webhook erstellen" });
    await dialog.getByRole("textbox", { name: "Name" }).fill(" Build ");
    const channel = dialog.getByRole("combobox", { name: "Kanal" });
    expect(channel.element().textContent).toBe("#allgemein#news");
    await channel.selectOptions("#news");
    await dialog.getByRole("button", { name: "Webhook erstellen" }).click();

    const address = page.getByRole("dialog", { name: "Adresse von Build" });
    await expect
      .element(address.getByRole("textbox", { name: "Adresse" }))
      .toHaveValue(ADDRESS);
    await address.getByRole("button", { name: "Adresse kopieren" }).click();
    expect(sent.copy).toHaveBeenCalledWith(ADDRESS);
    await address.getByRole("button", { name: "Fertig" }).click();
    await expect.element(address).not.toBeInTheDocument();

    await expect
      .element(page.getByText(/^#news · Adresse endet auf pQ6r · .*Ada/))
      .toBeVisible();
    expect(document.body.innerHTML).not.toContain(TOKEN);
  });

  it("shows the address also when the dialog is closed before the answer", async () => {
    const answer = sent.api.getMockImplementation()!;
    let release = () => {};
    const held = new Promise<void>((resolve) => (release = resolve));
    sent.api.mockImplementation(async (path, options) => {
      if (options?.method === "POST") await held;
      return answer(path, options);
    });
    await show();
    await button("Webhook erstellen").click();
    const dialog = page.getByRole("dialog", { name: "Webhook erstellen" });
    await dialog.getByRole("textbox", { name: "Name" }).fill("Build");
    await dialog.getByRole("button", { name: "Webhook erstellen" }).click();
    await userEvent.keyboard("{Escape}");
    await expect.element(dialog).not.toBeInTheDocument();
    release();
    await expect
      .element(page.getByRole("textbox", { name: "Adresse" }))
      .toHaveValue(ADDRESS);
  });

  it("renames one, allows its mentions, gives it a new address and deletes it", async () => {
    webhooks = [webhook("w1", "Build")];
    await show();
    await button("Build bearbeiten").click();
    const mentions = page.getByRole("switch", { name: /Erwähnungen erlauben/ });
    await mentions.click();
    await expect.element(mentions).toBeChecked();
    expect(webhooks[0]!.allow_mentions).toBe(true);
    await page.getByRole("textbox", { name: "Name" }).fill("Release");
    await button("Speichern").click();

    await button("Neue Adresse für Release").click();
    await button("Neue Adresse").click();
    const address = page.getByRole("dialog", { name: "Adresse von Release" });
    await expect
      .element(address.getByRole("textbox", { name: "Adresse" }))
      .toHaveValue(ADDRESS);
    await address.getByRole("button", { name: "Adresse kopieren" }).click();
    await address.getByRole("button", { name: "Fertig" }).click();

    await button("Release löschen").click();
    await button("Löschen").click();
    await expect
      .element(page.getByText("Dieser Server hat noch keine Webhooks."))
      .toBeVisible();
  });

  it("says who may allow mentions when it is refused", async () => {
    webhooks = [webhook("w1", "Build")];
    await show();
    await button("Build bearbeiten").click();
    const mentions = page.getByRole("switch", { name: /Erwähnungen erlauben/ });
    await expect.element(mentions).toBeVisible();
    sent.api.mockRejectedValue(new ApiError("permission_not_held", 403, ""));
    await mentions.click();
    await expect
      .element(page.getByText(/wer selbst alle erwähnen darf/))
      .toBeVisible();
    await expect.element(mentions).not.toBeChecked();
  });
});
