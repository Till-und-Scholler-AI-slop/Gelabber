// Einstellungen → Datenschutz: who may send the account requests (GEL-320)
// and see its whole card (GEL-102), whether the device saves conversations
// (GEL-339), and the trusted domains (GEL-161).
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { usePrivacyBridge } from "../account/privacy.ts";
import { useSession } from "../auth/store.ts";
import { trustDomain, useTrustedDomains } from "../messages/externalLinks.tsx";
import { savesConversations, useSavingChoice } from "../saved/preference.ts";
import type { AccountFrame } from "../ws/protocol.ts";
import { PrivacyArea } from "./PrivacyArea.tsx";
import { signIn } from "../auth/session.testing.ts";

const server = vi.hoisted(() => ({
  api: vi.fn(),
  account: undefined as ((frame: AccountFrame) => void) | undefined,
}));
vi.mock("../api/client.ts", async (original) => ({
  ...(await original<typeof import("../api/client.ts")>()),
  api: server.api,
}));
vi.mock("../ws/client.ts", async (original) => ({
  ...(await original<typeof import("../ws/client.ts")>()),
  getGateway: () => ({
    onAccount: (listener: (frame: AccountFrame) => void) => {
      server.account = listener;
      return () => {};
    },
  }),
}));

const STORAGE_KEY = "gelabber.trustedDomains";
const empty = "Noch keine.";

function Area() {
  usePrivacyBridge();
  return <PrivacyArea />;
}

const renderArea = () =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Area />
    </QueryClientProvider>,
  );

beforeEach(() => {
  localStorage.removeItem(STORAGE_KEY);
  useTrustedDomains.setState({ domains: [] });
});

it("lists a domain as soon as it is trusted, and removes it", async () => {
  await renderArea();
  await expect.element(page.getByText(empty)).toBeVisible();

  trustDomain("zeitung.example");
  trustDomain("blog.example");
  const listed = () =>
    page
      .getByRole("button", { name: "Entfernen" })
      .elements()
      .map(
        (button) =>
          button.closest(".setting-row")?.firstElementChild?.textContent,
      );
  await expect.poll(listed).toEqual(["blog.example", "zeitung.example"]);

  await userEvent.click(
    page.getByRole("button", { name: "Entfernen" }).first(),
  );
  await expect.poll(listed).toEqual(["zeitung.example"]);
  expect(JSON.parse(localStorage.getItem(STORAGE_KEY)!)).toEqual([
    "zeitung.example",
  ]);
});

it("keeps the choice to save conversations on this device (GEL-339)", async () => {
  useSavingChoice.setState({ choice: null });
  await renderArea();
  const saving = page.getByRole("switch", {
    name: /^Letzte Unterhaltungen auf diesem Gerät speichern/,
  });
  // A browser tab saves nothing until someone asks for it.
  await expect.element(saving).not.toBeChecked();
  await userEvent.click(saving);
  await expect.element(saving).toBeChecked();
  expect(savesConversations()).toBe(true);
  await userEvent.click(saving);
  await expect.element(saving).not.toBeChecked();
  expect(savesConversations()).toBe(false);
});

describe("who may send requests (GEL-320)", () => {
  /** What the server keeps; a `PUT` changes it unless told to fail. */
  let stored: {
    message_requests: boolean;
    friend_requests: string;
    card_friends_only: boolean;
  };
  let refuse: Promise<never> | null;
  /** Set: a `GET` never answers. */
  let silent: boolean;
  const gets = () =>
    server.api.mock.calls.filter(([, options]) => !options?.method).length;

  beforeEach(() => {
    stored = {
      message_requests: false,
      friend_requests: "code",
      card_friends_only: false,
    };
    refuse = null;
    silent = false;
    server.api.mockImplementation(
      async (path: string, options?: { method?: string; body?: object }) => {
        expect(path).toBe("/privacy");
        if (options?.method !== "PUT")
          return silent ? new Promise(() => {}) : stored;
        if (refuse) return refuse;
        stored = { ...stored, ...options.body };
        return stored;
      },
    );
    signIn("u1", "Ada");
  });
  afterEach(() => {
    server.api.mockReset();
    useSession.setState({ status: "anonymous", user: null });
  });

  const messages = () =>
    page.getByRole("switch", {
      name: /^Nachrichtenanfragen von Servermitgliedern/,
    });
  const friends = () =>
    page.getByRole("combobox", { name: /^Freundschaftsanfragen von/ });

  it("shows the stored values", async () => {
    await renderArea();
    await expect.element(messages()).not.toBeChecked();
    await expect.element(friends()).toHaveValue("code");
  });

  it("saves a change at once", async () => {
    await renderArea();
    await expect.element(friends()).toHaveValue("code");
    await friends().selectOptions("servers");
    expect(server.api).toHaveBeenCalledWith("/privacy", {
      method: "PUT",
      body: { friend_requests: "servers" },
    });
    await userEvent.click(messages());
    expect(server.api).toHaveBeenCalledWith("/privacy", {
      method: "PUT",
      body: { message_requests: true },
    });
    await expect.element(messages()).toBeChecked();
    await expect.element(friends()).toHaveValue("servers");
  });

  it("shows the full card only to friends, and says what others still see (GEL-102)", async () => {
    await renderArea();
    const card = page.getByRole("switch", {
      name: /^Ganzes Profil nur Freunden/,
    });
    await expect.element(card).toBeEnabled();
    await expect.element(card).not.toBeChecked();
    await expect
      .element(page.getByText(/^Andere sehen nur Name, Bild/))
      .toBeVisible();
    await userEvent.click(card);
    expect(server.api).toHaveBeenCalledWith("/privacy", {
      method: "PUT",
      body: { card_friends_only: true },
    });
    await expect.element(card).toBeChecked();
  });

  it("shows a change before the server answers, and takes it back when refused", async () => {
    const refusal = Promise.withResolvers<never>();
    refuse = refusal.promise;
    await renderArea();
    await expect.element(messages()).not.toBeChecked();
    await userEvent.click(messages());
    await expect.element(messages()).toBeChecked();
    // What was shown before comes back without asking the server again.
    silent = true;
    refusal.reject(new Error("refused"));
    await expect.element(messages()).not.toBeChecked();
    await expect
      .element(page.getByRole("alert"))
      .toHaveTextContent("Nicht gespeichert. Versuche es noch einmal.");
  });

  it("reads them again when another device changed them", async () => {
    await renderArea();
    await expect.element(friends()).toHaveValue("code");
    const before = gets();
    stored = { ...stored, message_requests: true, friend_requests: "none" };
    server.account?.({ op: "nn" });
    expect(gets()).toBe(before);
    server.account?.({ op: "pv" });
    await expect.element(friends()).toHaveValue("none");
    await expect.element(messages()).toBeChecked();
    expect(gets()).toBe(before + 1);
  });
});
