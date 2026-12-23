import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

// Data, so nothing is fetched. The still is smaller than the picture, as the
// server never enlarges one.
const picture = (width: number, height: number) =>
  `data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='${width}' height='${height}'/%3E`;
vi.mock("../messages/api.ts", async (original) => ({
  ...(await original<typeof import("../messages/api.ts")>()),
  attachmentUrl: (id: string) => `${picture(300, 200)}#${id}`,
  thumbnailUrl: (id: string, edge: number) =>
    `${picture(150, 100)}#${id}-${edge}`,
}));
const server = vi.hoisted(() => ({ api: vi.fn() }));
vi.mock("../api/client.ts", async (original) => ({
  ...(await original<typeof import("../api/client.ts")>()),
  api: server.api,
}));

import { useSession } from "../auth/store.ts";
import { useInterfacePreferences } from "../interface/preferences.ts";
import {
  resetDisplaySettingsForTests,
  useDisplaySettings,
} from "../messages/displaySettings.ts";
import type { Attachment, Gif } from "../messages/types.ts";
import { AttachmentList } from "./Attachments.tsx";
import GifPicker from "./GifPicker.tsx";
import { OpenViewer } from "./openViewer.ts";
import "./chat.css";

const upload: Attachment = {
  id: "katze",
  filename: "katze.gif",
  content_type: "image/gif",
  size: 1024 * 1024,
  width: 300,
  height: 200,
  animated: true,
  thumbnail: true,
};

const motion = (choice: "full" | "reduce") =>
  useInterfacePreferences.getState().patch({ motion: choice });

beforeEach(async () => {
  // Hovering plays: the pointer may stand where the picture appears.
  await userEvent.hover(document.body, { position: { x: 900, y: 600 } });
  motion("full");
});
afterEach(() => {
  resetDisplaySettingsForTests();
  useInterfacePreferences.getState().patch({ motion: "system" });
});

const play = () => page.getByRole("button", { name: "katze.gif, Animation" });
const box = () => {
  const { width, height } = document
    .querySelector(".lr-attachment-image")!
    .getBoundingClientRect();
  return [width, height];
};
const drawn = () =>
  document.querySelector<HTMLImageElement>(".lr-attachment-image img");

describe.each([
  [
    "with autoplay off",
    () => useDisplaySettings.setState({ autoplay_gifs: false }),
  ],
  ["under reduced motion", () => motion("reduce")],
])("an uploaded animation %s (GEL-244)", (_name, stop) => {
  beforeEach(stop);

  it("rests on its thumbnail, and plays under the pointer", async () => {
    await render(<AttachmentList attachments={[upload]} />);
    await expect.element(play()).toHaveAttribute("aria-pressed", "false");
    expect(drawn()?.src).toMatch(/#katze-400$/);
    await expect.poll(() => drawn()!.complete).toBe(true);
    expect(box()).toEqual([300, 200]);
    await userEvent.hover(
      page.getByRole("link", { name: "katze.gif vergrößern" }),
    );
    await expect.element(play()).toHaveAttribute("aria-pressed", "true");
    expect(drawn()?.src).toMatch(/#katze$/);
    await expect.poll(() => drawn()!.complete).toBe(true);
    expect(box()).toEqual([300, 200]);
    await userEvent.hover(document.body, { position: { x: 900, y: 600 } });
    await expect.element(play()).toHaveAttribute("aria-pressed", "false");
  });

  it("plays while the keyboard is on it, and stays as chosen", async () => {
    const opened = vi.fn();
    await render(
      <OpenViewer.Provider value={opened}>
        <AttachmentList attachments={[upload]} />
      </OpenViewer.Provider>,
    );
    await expect.element(play()).toHaveAttribute("aria-pressed", "false");
    await userEvent.tab();
    await expect.element(play()).toHaveAttribute("aria-pressed", "true");
    // As a tap gives it: a click with neither pointer nor focus before.
    (document.activeElement as HTMLElement).blur();
    await expect.element(play()).toHaveAttribute("aria-pressed", "false");
    (play().element() as HTMLElement).click();
    await expect.element(play()).toHaveAttribute("aria-pressed", "true");
    expect(drawn()?.src).toMatch(/#katze$/);
    (play().element() as HTMLElement).click();
    await expect.element(play()).toHaveAttribute("aria-pressed", "false");
    expect(opened).not.toHaveBeenCalled();
  });
});

it("keeps the picture's room until the server has a still", async () => {
  useDisplaySettings.setState({ autoplay_gifs: false });
  await render(
    <AttachmentList attachments={[{ ...upload, thumbnail: false }]} />,
  );
  await expect.element(play()).toHaveAttribute("aria-pressed", "false");
  expect(drawn()).toBeNull();
  expect(box()).toEqual([300, 200]);
  await userEvent.hover(
    page.getByRole("link", { name: "katze.gif vergrößern" }),
  );
  await expect.poll(() => drawn()?.src).toMatch(/#katze$/);
});

it("plays an upload on its own, without a button, while both allow it", async () => {
  await render(<AttachmentList attachments={[upload]} />);
  await expect
    .element(page.getByRole("img", { name: "katze.gif" }))
    .toBeVisible();
  expect(drawn()?.src).toMatch(/#katze$/);
  expect(play().query()).toBeNull();
});

it("shows stills in the GIF picker and plays the one pointed at", async () => {
  useDisplaySettings.setState({ autoplay_gifs: false });
  const gif = (name: string): Gif => ({
    provider: "klipy",
    slug: name,
    title: name,
    width: 200,
    height: 150,
    url: `https://static.klipy.com/${name}.webp`,
    still: `https://static.klipy.com/${name}.jpg`,
  });
  server.api.mockImplementation(async (path: string) =>
    path.startsWith("/gifs/favourites")
      ? { gifs: [], max: 100 }
      : { gifs: [gif("Hund"), gif("Katze")], next_page: null },
  );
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
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <GifPicker onSelect={() => {}} />
    </QueryClientProvider>,
  );
  const tile = (name: string) =>
    page.getByRole("button", { name: `GIF: ${name}`, exact: true });
  // The relay is not there: what each tile asks it for is what counts.
  const asked = new Set<string>();
  const watch = new MutationObserver(note);
  function note() {
    for (const img of document.querySelectorAll(".lr-gif-tile img"))
      asked.add(decodeURIComponent(img.getAttribute("src")!).split("/").pop()!);
  }
  watch.observe(document.body, {
    subtree: true,
    childList: true,
    attributeFilter: ["src"],
  });
  await expect.element(tile("Hund")).toBeVisible();
  note();
  expect([...asked].filter((name) => name.endsWith(".webp"))).toEqual([]);
  await userEvent.hover(tile("Hund"));
  await expect.poll(() => [...asked]).toContain("Hund.webp");
  expect(asked).not.toContain("Katze.webp");
  watch.disconnect();
});
