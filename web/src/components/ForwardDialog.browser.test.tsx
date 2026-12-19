import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

type Post = { path: string; body: Record<string, unknown> };
const sent = vi.hoisted(() => ({
  posts: [] as Post[],
  /** Answers for the next posts, in order; an accepted one after them. */
  failures: [] as (Error | null)[],
  /** The posts answer once this is done. */
  held: Promise.resolve(),
}));
vi.mock("../api/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../api/client.ts")>()),
  api: async (path: string, options?: { body: Post["body"] }) => {
    if (!options?.body) return [];
    sent.posts.push({ path, body: options.body });
    await sent.held;
    const failure = sent.failures.shift();
    if (failure) throw failure;
    return {
      id: crypto.randomUUID(),
      revision: 1,
      channel_id: path.split("/")[2],
      author: { id: "me", name: "Ada", avatar_url: null },
      content: "",
      created_at: "2026-11-27T18:00:00Z",
      edited_at: null,
      attachments: [],
      reactions: [],
      mentions: [],
      mention_everyone: false,
    };
  },
}));
const clipboard = vi.hoisted(() => ({
  copyText: vi.fn<(text: string) => Promise<boolean>>(async () => true),
}));
vi.mock("../servers/clipboard.ts", () => clipboard);
vi.mock("../auth/scope.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../auth/scope.ts")>()),
  useUserId: () => "me",
}));
vi.mock("../servers/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/queries.ts")>()),
  useServers: () => ({ data: [] }),
  useServerDetails: () => [],
}));
vi.mock("../dms/queries.ts", async (importOriginal) => {
  const data = ["Mia", "Tom", "Ben", "Eva", "Kim", "Lea"].map((name) => ({
    id: `dm-${name}`,
    kind: "dm",
    created_at: "2026-09-13T00:00:00Z",
    peer: { id: `u-${name}`, name, avatar_url: null },
  }));
  return {
    ...(await importOriginal<typeof import("../dms/queries.ts")>()),
    useDms: () => ({ data }),
  };
});

import { ApiError } from "../api/client.ts";
import { ForwardDialog } from "./ForwardDialog.tsx";
import { clearToasts, useToasts } from "./toasts.ts";

beforeEach(() => {
  sent.posts = [];
  sent.failures = [];
  clearToasts();
});

async function open() {
  const onClose = vi.fn();
  const screen = await render(
    <QueryClientProvider client={new QueryClient()}>
      <ForwardDialog
        target={{
          id: "m1",
          path: "/s/s1/c/c1",
          author: "Ada",
          excerpt: "Treffen um acht",
          files: false,
          textOnly: true,
        }}
        onClose={onClose}
      />
    </QueryClientProvider>,
  );
  const option = (name: string) =>
    screen.getByRole("option", { name: new RegExp(`\\b${name}\\b`) });
  const pick = (name: string) => option(name).click();
  return { screen, onClose, option, pick };
}

const send = () => page.getByRole("button", { name: "Senden" });

it("forwards to each chosen conversation, the comment right after the message", async () => {
  const { screen, onClose, pick } = await open();
  await expect.element(send()).toBeDisabled();
  await pick("Mia");
  await screen.getByRole("combobox").fill("to");
  await pick("Tom");
  await screen.getByLabelText("Kommentar (optional)").fill(" Schau mal ");
  await send().click();
  await vi.waitFor(() => expect(onClose).toHaveBeenCalledOnce());
  expect(sent.posts).toEqual(
    ["Mia", "Tom"].flatMap((name) => [
      {
        path: `/channels/dm-${name}/messages`,
        body: { forward_of: "m1", nonce: expect.any(String) },
      },
      {
        path: `/channels/dm-${name}/messages`,
        body: {
          content: "Schau mal",
          attachment_ids: [],
          nonce: expect.any(String),
        },
      },
    ]),
  );
  expect(new Set(sent.posts.map((post) => post.body.nonce)).size).toBe(4);
});

it("takes at most five conversations", async () => {
  const { screen, option, pick } = await open();
  for (const name of ["Mia", "Tom", "Ben", "Eva", "Kim"]) await pick(name);
  await expect
    .element(screen.getByText("Höchstens 5 Unterhaltungen."))
    .toBeVisible();
  await expect.element(option("Lea")).toHaveAttribute("aria-disabled", "true");
  await screen.getByRole("button", { name: "Mia entfernen" }).click();
  await pick("Lea");
  await expect.element(option("Lea")).toHaveAttribute("aria-selected", "true");
});

it("keeps what failed with its reason and sends only that again", async () => {
  const refused = new ApiError("forbidden", 403, "");
  const lost = new ApiError("network", 0, "");
  // Mia refuses the message; Tom's comment gets lost.
  sent.failures = [refused, null, lost, null, null];
  const { screen, onClose, pick } = await open();
  for (const name of ["Mia", "Tom", "Ben"]) await pick(name);
  await screen.getByLabelText("Kommentar (optional)").fill("Hallo");
  await send().click();
  const failures = screen.getByRole("alert");
  await expect.element(failures.getByText(/^Mia: /)).toBeVisible();
  await expect
    .element(
      failures.getByText(/^Tom: Weitergeleitet, aber der Kommentar fehlt\./),
    )
    .toBeVisible();
  expect(failures.getByRole("listitem").all()).toHaveLength(2);
  expect(onClose).not.toHaveBeenCalled();
  const [mia, , comment] = sent.posts;

  sent.posts = [];
  await send().click();
  await vi.waitFor(() => expect(onClose).toHaveBeenCalledOnce());
  // The same nonces: what arrived after all is not sent twice.
  expect(sent.posts).toEqual([
    mia,
    {
      path: "/channels/dm-Mia/messages",
      body: expect.objectContaining({ content: "Hallo" }),
    },
    comment,
  ]);
});

it("sends on after it was closed and tells what failed", async () => {
  sent.failures = [null, new ApiError("forbidden", 403, "")];
  const { screen, onClose, pick } = await open();
  for (const name of ["Mia", "Tom", "Ben"]) await pick(name);
  let answer = () => {};
  sent.held = new Promise((resolve) => (answer = resolve));
  await send().click();
  await vi.waitFor(() => expect(sent.posts).toHaveLength(1));
  await screen.unmount();
  answer();
  await vi.waitFor(() => expect(sent.posts).toHaveLength(3));
  await vi.waitFor(() =>
    expect(useToasts.getState().toasts.map((toast) => toast.message)).toEqual([
      expect.stringMatching(/^Tom: /),
    ]),
  );
  expect(onClose).not.toHaveBeenCalled();
});

it("copies the message's link", async () => {
  const { screen } = await open();
  await screen.getByRole("button", { name: "Link kopieren" }).click();
  expect(clipboard.copyText).toHaveBeenCalledWith(
    `${location.origin}/s/s1/c/c1?m=m1`,
  );
});
