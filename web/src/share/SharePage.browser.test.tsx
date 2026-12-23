// GEL-348: from a share on the device to the composer of the conversation
// picked for it, with the page, the picker and the composer of the app.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const sent = vi.hoisted(() => ({ mutate: vi.fn() }));
vi.mock("../messages/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../messages/queries.ts")>()),
  useSendMessage: () => sent,
}));

import "../index.css";
import { useSession } from "../auth/store.ts";
import type { User } from "../auth/types.ts";
import { Composer } from "../components/Composer.tsx";
import { clearToasts, useToasts } from "../components/toasts.ts";
import { bindDraftAccount, saveDraft } from "../messages/drafts.ts";
import { useRecentPlaces } from "../servers/recentPlaces.ts";
import { clearLanding } from "./landing.ts";
import { SharePage } from "./SharePage.tsx";
import { dropShare, waitingShare } from "./store.ts";
import { shareToWorker } from "./worker.testing.ts";

const dm = (name: string, more: object = {}) => ({
  id: `dm-${name}`,
  kind: "dm",
  created_at: "2026-09-13T00:00:00Z",
  peer: { id: `u-${name}`, name, avatar_url: null },
  ...more,
});
const ANSWERS: Record<string, unknown> = {
  "/api/dms": [
    dm("Mia"),
    dm("Tom"),
    dm("Ben", { blocked: true }),
    dm("Eva", { request: { incoming: false, remaining: 1 } }),
  ],
  "/api/me/upload-quota": {
    used: 0,
    limit: null,
    resets_at: "2026-12-24T00:00:00Z",
    file_max: 5 * 1024,
    message_max: 50 * 1024,
  },
};

beforeEach(() => {
  sent.mutate.mockReset();
  clearToasts();
  clearLanding();
  useRecentPlaces.setState({ byUser: {} });
  useSession.setState({
    status: "authenticated",
    user: { id: "u1", name: "Ada" } as User,
  });
  bindDraftAccount("u1");
  const real = window.fetch;
  vi.spyOn(window, "fetch").mockImplementation(async (input, init) => {
    const address = input instanceof Request ? input.url : String(input);
    const { pathname } = new URL(address, location.href);
    return pathname.startsWith("/api/")
      ? Response.json(ANSWERS[pathname] ?? [])
      : real(input, init);
  });
});
afterEach(async () => {
  vi.restoreAllMocks();
  bindDraftAccount(null);
  const left = await waitingShare(null);
  if (left) await dropShare(left);
});

/** The page at `/share` after `fields` were shared to the app. */
async function openShare(
  fields: Parameters<typeof shareToWorker>[0] | null,
  { failed }: { failed?: boolean } = {},
) {
  if (fields) await shareToWorker(fields);
  const root = createRootRoute({ component: Outlet });
  const conversation = createRoute({
    getParentRoute: () => root,
    path: "/d/$channelId",
    component: function Conversation() {
      const { channelId } = conversation.useParams();
      return (
        <div className="lr-message-pane">
          <Composer
            handle={null}
            channelId={channelId}
            channelName={channelId}
            canSend
            canSendFiles={channelId !== "dm-Eva"}
            textOnly={channelId === "dm-Eva"}
            mention="@"
            author={{ id: "u1", name: "Ada", avatar_url: null }}
            attempts={[]}
            onSent={() => {}}
            onShowAttempt={() => {}}
          />
        </div>
      );
    },
  });
  const router = createRouter({
    routeTree: root.addChildren([
      createRoute({
        getParentRoute: () => root,
        path: "/share",
        component: () => <SharePage failed={failed} />,
      }),
      createRoute({
        getParentRoute: () => root,
        path: "/",
        component: () => <p>Startseite</p>,
      }),
      conversation,
    ]),
    history: createMemoryHistory({ initialEntries: ["/share"] }),
  });
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={router as never} />
    </QueryClientProvider>,
  );
}

const file = (name: string, size = 4) =>
  new File(["x".repeat(size)], name, { type: "image/png" });
const picker = page.getByRole("dialog", { name: "Teilen in …" });
const option = (name: string) =>
  picker.getByRole("option", { name: new RegExp(`\\b${name}\\b`) });
const field = page.getByRole("combobox", { name: /^Nachricht an/ });
const attached = page
  .getByRole("list", { name: "Anhänge" })
  .getByRole("listitem");
const names = () =>
  picker
    .getByRole("option")
    .elements()
    .map((row) => /Mia|Tom|Ben|Eva/.exec(row.textContent)?.[0]);

describe("sharing to the app", () => {
  it("brings text and files into the composer picked, and sends nothing", async () => {
    await openShare({
      text: "Schau mal",
      url: "https://example.org/a",
      files: [
        file("a.png"),
        file("riesig.png", 5 * 1024 + 1),
        file("leer.png", 0),
      ],
    });
    await expect.element(picker.getByText(/^Schau mal/)).toBeVisible();
    await expect.element(picker.getByText("a.png")).toBeVisible();
    await expect
      .element(picker.getByRole("alert"))
      .toHaveTextContent(
        "riesig.png: Die Datei ist zu groß (max. 5 KB).leer.png ist leer.",
      );

    await option("Tom").click();
    await expect.element(field).toHaveValue("Schau mal\nhttps://example.org/a");
    await expect.element(attached).toHaveLength(1);
    await expect.element(attached.getByText("a.png")).toBeVisible();
    expect(sent.mutate).not.toHaveBeenCalled();
    await expect.poll(() => waitingShare("u1")).toBeNull();
  });

  it("opens with the focus on the search, however many files there are", async () => {
    await openShare({
      text: "Hallo",
      files: Array.from({ length: 30 }, (_, n) => file(`bild-${n}.png`)),
    });
    await expect.element(picker.getByText("bild-9.png")).toBeVisible();
    await expect.element(picker.getByRole("combobox")).toHaveFocus();
  });

  it("goes behind a draft and the files it has", async () => {
    saveDraft("u1", "dm-Mia", {
      text: "Entwurf",
      files: Array.from({ length: 9 }, (_, n) => file(`${n}.png`)),
    });
    await openShare({ text: "Neu", files: [file("a.png"), file("b.png")] });
    await option("Mia").click();
    await expect.element(field).toHaveValue("Entwurf\nNeu");
    await expect.element(attached).toHaveLength(10);
    await expect
      .element(page.getByRole("alert"))
      .toHaveTextContent(
        "Nicht angehängt: b.png. Höchstens 10 Dateien pro Nachricht.",
      );
  });

  it("lists where the person may write, the conversation opened last first", async () => {
    useRecentPlaces.getState().visit("u1", "dm-Tom");
    await openShare({ text: "Hallo" });
    await expect.element(option("Tom")).toBeVisible();
    expect(names()).toEqual(["Tom", "Mia", "Eva"]);
  });

  it("lists only conversations with files for files alone", async () => {
    await openShare({ files: [file("a.png")] });
    await expect.element(option("Mia")).toBeVisible();
    expect(names()).toEqual(["Mia", "Tom"]);
  });

  it("keeps the text where files may not be sent, and says so", async () => {
    await openShare({ text: "Hallo", files: [file("a.png")] });
    await option("Eva").click();
    await expect.element(field).toHaveValue("Hallo");
    await expect
      .element(page.getByRole("alert"))
      .toHaveTextContent(
        "Nicht angehängt: a.png. Hier kannst du keine Dateien senden.",
      );
    await expect.element(attached).not.toBeInTheDocument();
  });

  it("offers a text over the limit as a file until that is answered", async () => {
    await openShare({ text: "a".repeat(2001) });
    await option("Mia").click();
    await expect
      .element(page.getByText(/^Der geteilte Text ist zu lang/))
      .toBeVisible();
    await userEvent.fill(field, "Siehe Datei");
    await page.getByRole("button", { name: "Als Textdatei anhängen" }).click();
    await expect.element(attached.getByText("message.txt")).toBeVisible();
    await expect.element(field).toHaveValue("Siehe Datei");
    await expect
      .element(page.getByText(/^Der geteilte Text ist zu lang/))
      .not.toBeInTheDocument();
  });

  it("forgets the share when it is cancelled", async () => {
    await openShare({ text: "Hallo" });
    await picker.getByRole("button", { name: "Schließen" }).click();
    await expect.element(page.getByText("Startseite")).toBeVisible();
    await expect.poll(() => waitingShare("u1")).toBeNull();
  });

  it.each([
    [{ failed: true }, "Das Geteilte konnte nicht übernommen werden."],
    [{}, "Es liegt nichts Geteiltes mehr bereit."],
  ])("leads to the start page and says why (%o)", async (at, reason) => {
    await openShare(null, at);
    await expect.element(page.getByText("Startseite")).toBeVisible();
    expect(useToasts.getState().toasts.map((toast) => toast.message)).toEqual([
      expect.stringContaining(reason),
    ]);
  });
});
