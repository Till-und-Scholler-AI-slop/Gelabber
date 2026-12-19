// Files dragged over the window (GEL-307): the hint where nothing takes them,
// the real composer's pane as the part that does.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

vi.mock("../gifs/queries.ts", () => ({
  useGifStatus: () => ({ data: { enabled: false } }),
}));

import { useSession } from "../auth/store.ts";
import { Composer } from "./Composer.tsx";
import { DropHint } from "./DropHint.tsx";
import { Modal } from "./Modal.tsx";
import { clearToasts, useToasts } from "./toasts.ts";

const hint = () =>
  page.getByText("Zieh Dateien auf den Chat, um sie anzuhängen.");
const toasts = () => useToasts.getState().toasts.map((toast) => toast.message);

beforeEach(() => {
  clearToasts();
  // The composer keeps its draft per signed-in account.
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

async function open({ signedIn = true, dialog = false } = {}) {
  const screen = await render(
    <QueryClientProvider client={new QueryClient()}>
      <nav>Seitenleiste</nav>
      <div className="lr-message-pane">
        <Composer
          handle={null}
          channelId="drop"
          channelName="allgemein"
          canSend
          canSendFiles
          mention="#"
          author={{ id: "u1", name: "Ada", avatar_url: null }}
          attempts={[]}
          onSent={() => {}}
          onShowAttempt={() => {}}
        />
      </div>
      <Modal open={dialog} onClose={() => {}} title="Einstellungen">
        Inhalt
      </Modal>
      <DropHint signedIn={signedIn} />
    </QueryClientProvider>,
  );
  const aside = page.getByText("Seitenleiste").element();
  const pane = screen.container.querySelector(".lr-message-pane")!;
  return { aside, pane };
}

/** One drag event; whether the browser's own handling was prevented. */
function drag(type: string, on: Element, files = true): boolean {
  const dataTransfer = new DataTransfer();
  if (files) dataTransfer.items.add(new File(["a"], "a.txt"));
  else dataTransfer.setData("text/plain", "a");
  return !on.dispatchEvent(
    new DragEvent(type, { dataTransfer, bubbles: true, cancelable: true }),
  );
}

it("says where to drop files while they are over anything but the chat", async () => {
  const { aside, pane } = await open();
  expect(drag("dragover", aside)).toBe(true);
  await expect.element(hint()).toBeVisible();
  drag("dragenter", pane);
  drag("dragover", pane);
  await expect.element(hint()).not.toBeInTheDocument();
  await expect.element(page.getByText("Loslassen zum Anhängen")).toBeVisible();
  drag("dragleave", pane);
  drag("dragover", aside);
  await expect.element(hint()).toBeVisible();
  // Out of the window.
  drag("dragleave", aside);
  await expect.element(hint()).not.toBeInTheDocument();
});

it("shows over an open dialog", async () => {
  await open({ dialog: true });
  const dialog = page.getByRole("dialog", { name: "Einstellungen" }).element();
  drag("dragover", dialog);
  await expect.element(hint()).toBeVisible();
  const opened = (hint().element() as HTMLElement).matches(":popover-open");
  expect(opened).toBe(true);
});

it("says that a drop beside the chat attached nothing", async () => {
  const { aside, pane } = await open();
  drag("dragover", aside);
  expect(drag("drop", aside)).toBe(true);
  expect(toasts()).toEqual(["Nichts angehängt. Zieh Dateien auf den Chat."]);
  await expect.element(hint()).not.toBeInTheDocument();
  clearToasts();
  drag("dragover", pane);
  drag("drop", pane);
  await expect.element(page.getByText("a.txt")).toBeVisible();
  expect(toasts()).toEqual([]);
});

it("leaves a drag without files alone", async () => {
  const { aside } = await open();
  expect(drag("dragover", aside, false)).toBe(false);
  expect(drag("drop", aside, false)).toBe(false);
  await expect.element(hint()).not.toBeInTheDocument();
  expect(toasts()).toEqual([]);
});

it("says nothing about a picture dragged from the app itself", async () => {
  const { aside } = await open();
  drag("dragstart", aside);
  expect(drag("dragover", aside)).toBe(true);
  expect(drag("drop", aside)).toBe(true);
  await expect.element(hint()).not.toBeInTheDocument();
  expect(toasts()).toEqual([]);
  // The next drag comes from outside again.
  drag("dragover", aside);
  await expect.element(hint()).toBeVisible();
});

it("keeps a file from replacing the app, and says nothing, signed out", async () => {
  const { aside } = await open({ signedIn: false });
  expect(drag("dragover", aside)).toBe(true);
  expect(drag("drop", aside)).toBe(true);
  await expect.element(hint()).not.toBeInTheDocument();
  expect(toasts()).toEqual([]);
});
