import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent, type Locator } from "vitest/browser";
import { render } from "vitest-browser-react";

import type { ServerAdmin, TransferCandidate } from "./types.ts";

type Request = { method: string; path: string; body: unknown };

const fixture = vi.hoisted(() => ({
  owned: [] as ServerAdmin[],
  candidates: [] as TransferCandidate[],
  /** The search whose results have not arrived: the list is the one before. */
  loading: null as string | null,
  searched: vi.fn(),
  refresh: vi.fn(),
  notify: vi.fn(),
  requests: [] as Request[],
  /** What the server answers; set before each test. */
  answer: null as unknown as (request: Request) => Response,
}));
vi.mock("./queries.ts", () => ({
  useOperatorOverview: () => ({ data: { mail: true } }),
  useOperatorOwnedServers: () => ({
    data: { servers: fixture.owned, total: fixture.owned.length },
    isError: false,
  }),
  useTransferCandidates: (_server: string, q: string) => {
    fixture.searched(q);
    return {
      data: { members: fixture.candidates },
      isError: false,
      isPlaceholderData: q === fixture.loading,
    };
  },
  useOperatorRefresh: () => fixture.refresh,
}));
vi.mock("../components/toasts.ts", () => ({
  notify: fixture.notify,
  notifyError: vi.fn(),
}));

import {
  DeleteAccountDialog,
  TransferServerDialog,
} from "./OwnershipDialogs.tsx";

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });

const server = (id: string, name: string, members: number): ServerAdmin => ({
  id,
  name,
  icon_url: null,
  created_at: "2026-10-01T10:00:00Z",
  owner: { id: "tom", name: "Tom", email: "tom@example.test" },
  members,
  storage_bytes: 0,
  directory: "off",
  open_reports: 0,
  blocked_at: null,
  blocked_reason: null,
  blocked_until: null,
  delisted_reason: null,
  delisted_until: null,
});
const ben: TransferCandidate = {
  id: "ben",
  name: "Ben",
  email: "ben@example.test",
  avatar_url: null,
};

beforeEach(() => {
  fixture.owned = [server("s1", "Abend", 3), server("s2", "Keller", 1)];
  fixture.candidates = [ben];
  fixture.loading = null;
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

const tom = { id: "tom", name: "Tom", email: "tom@example.test" };

async function deleteDialog() {
  const onClose = vi.fn();
  await render(<DeleteAccountDialog account={tom} onClose={onClose} />);
  const dialog = page.getByRole("dialog", { name: "Tom löschen?" });
  const abend = dialog.getByRole("radiogroup", {
    name: "Was mit Abend geschieht",
  });
  const keller = dialog.getByRole("radiogroup", {
    name: "Was mit Keller geschieht",
  });
  const submit = dialog.getByRole("button", { name: "Konto löschen" });
  return { dialog, abend, keller, submit, onClose };
}

async function fillEverything(
  dialog: Locator,
  abend: Locator,
  keller: Locator,
) {
  await userEvent.click(abend.getByRole("radio", { name: "Übertragen" }));
  await userEvent.selectOptions(
    dialog.getByLabelText("Neuer Inhaber"),
    "Ben (ben@example.test)",
  );
  await userEvent.click(keller.getByRole("radio", { name: "Löschen" }));
  await userEvent.fill(
    dialog.getByLabelText("Adresse des Kontos zur Bestätigung"),
    "Tom@Example.test",
  );
  await userEvent.fill(
    dialog.getByLabelText("Notiz für das Protokoll"),
    "Asked by mail",
  );
}

describe("deleting an account", () => {
  it("sends once every server has its fate, the address and a note", async () => {
    const { dialog, abend, keller, submit, onClose } = await deleteDialog();
    await expect.element(submit).toBeDisabled();
    // Nobody else is in Keller: it can only be deleted.
    await expect
      .element(keller.getByRole("radio", { name: "Übertragen" }))
      .toBeDisabled();
    await expect.element(dialog.getByText("3 Mitglieder")).toBeVisible();

    await userEvent.click(abend.getByRole("radio", { name: "Übertragen" }));
    await userEvent.click(keller.getByRole("radio", { name: "Löschen" }));
    await userEvent.fill(
      dialog.getByLabelText("Adresse des Kontos zur Bestätigung"),
      "Tom@Example.test",
    );
    await userEvent.fill(
      dialog.getByLabelText("Notiz für das Protokoll"),
      "Asked by mail",
    );
    // Abend still waits for its new owner.
    await expect.element(submit).toBeDisabled();
    await userEvent.selectOptions(
      dialog.getByLabelText("Neuer Inhaber"),
      "Ben (ben@example.test)",
    );
    await expect.element(submit).toBeEnabled();

    await userEvent.click(submit);
    await vi.waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(fixture.requests).toEqual([
      {
        method: "POST",
        path: "/api/operator/accounts/tom/delete",
        body: {
          email: "Tom@Example.test",
          note: "Asked by mail",
          servers: [
            { id: "s1", action: "transfer", to: "ben" },
            { id: "s2", action: "delete" },
          ],
        },
      },
    ]);
    expect(fixture.notify).toHaveBeenCalledWith("Tom ist gelöscht.");
    expect(fixture.refresh).toHaveBeenCalled();
  });

  it("asks again when the account's servers changed meanwhile", async () => {
    fixture.answer = () =>
      json(
        {
          error: "owns_servers",
          message: "Transfer or delete your servers first.",
          servers: [],
        },
        409,
      );
    const { dialog, abend, keller, submit, onClose } = await deleteDialog();
    await fillEverything(dialog, abend, keller);
    await userEvent.click(submit);
    await expect
      .element(dialog.getByRole("alert"))
      .toHaveTextContent(
        "Die Server des Kontos haben sich geändert. Entscheide noch einmal.",
      );
    expect(fixture.refresh).toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();
  });
});

describe("transferring a server", () => {
  it("sends the picked member and the note, and names the new owner", async () => {
    fixture.answer = () =>
      json({ ...server("s1", "Abend", 3), owner: { ...ben } });
    const onClose = vi.fn();
    await render(
      <TransferServerDialog
        server={{ id: "s1", name: "Abend" }}
        onClose={onClose}
      />,
    );
    const dialog = page.getByRole("dialog", { name: "Abend übertragen" });
    const submit = dialog.getByRole("button", {
      name: "Inhaberschaft übertragen",
    });
    await expect.element(submit).toBeDisabled();
    await userEvent.selectOptions(
      dialog.getByLabelText("Neuer Inhaber"),
      "Ben (ben@example.test)",
    );
    await userEvent.fill(
      dialog.getByLabelText("Notiz für das Protokoll"),
      " Tom asked ",
    );
    await userEvent.click(submit);
    await vi.waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(fixture.requests).toEqual([
      {
        method: "POST",
        path: "/api/operator/servers/s1/transfer",
        body: { user_id: "ben", note: "Tom asked" },
      },
    ]);
    expect(fixture.notify).toHaveBeenCalledWith("Abend gehört jetzt Ben.");
  });

  // GEL-805: a pick from the old list stayed chosen, unseen, once the
  // results came without that member.
  it("offers no pick until the results of the search are there", async () => {
    fixture.candidates = Array.from({ length: 50 }, (_, n) => ({
      ...ben,
      id: `m${n}`,
    }));
    const dialogOf = () => (
      <TransferServerDialog
        server={{ id: "s1", name: "Abend" }}
        onClose={vi.fn()}
      />
    );
    const screen = await render(dialogOf());
    const dialog = page.getByRole("dialog", { name: "Abend übertragen" });
    const picker = dialog.getByLabelText("Neuer Inhaber");
    await expect.element(picker).toBeEnabled();
    fixture.loading = "ada";
    await userEvent.fill(dialog.getByRole("searchbox"), "ada");
    // Before the search is asked, and while it is on its way.
    await expect.element(picker).toBeDisabled();
    await vi.waitFor(() =>
      expect(fixture.searched).toHaveBeenCalledWith("ada"),
    );
    await expect.element(picker).toBeDisabled();
    fixture.loading = null;
    fixture.candidates = [{ ...ben, id: "ada", name: "Ada" }];
    await screen.rerender(dialogOf());
    await expect.element(picker).toBeEnabled();
  });

  it("says at the picker when the member can no longer take it", async () => {
    fixture.answer = () =>
      json(
        {
          error: "validation_failed",
          message: "",
          fields: { user_id: "not_member" },
        },
        422,
      );
    await render(
      <TransferServerDialog
        server={{ id: "s1", name: "Abend" }}
        onClose={vi.fn()}
      />,
    );
    const dialog = page.getByRole("dialog", { name: "Abend übertragen" });
    const picker = dialog.getByLabelText("Neuer Inhaber");
    await userEvent.selectOptions(picker, "Ben (ben@example.test)");
    await userEvent.fill(dialog.getByLabelText("Notiz für das Protokoll"), "x");
    await userEvent.click(
      dialog.getByRole("button", { name: "Inhaberschaft übertragen" }),
    );
    await expect
      .element(picker)
      .toHaveAccessibleDescription(
        "Nur ein Mitglied, das sich anmelden kann, kann den Server übernehmen.",
      );
  });
});
