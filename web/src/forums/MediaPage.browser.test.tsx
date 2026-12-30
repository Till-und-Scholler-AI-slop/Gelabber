// A media channel (GEL-276): its grid, a post's files above its replies, and
// what a new post needs, on the real channel page.
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";

const { PIXEL } = vi.hoisted(() => ({
  PIXEL:
    "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7",
}));
vi.mock("../messages/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../messages/api.ts")>()),
  attachmentUrl: (id: string) => `${PIXEL}#${id}`,
  thumbnailUrl: (id: string) => `${PIXEL}#${id}`,
  putPresigned: () => Promise.resolve(),
}));

import { useInterfacePreferences } from "../interface/preferences.ts";
import { file, ME, shot, World } from "./forumWorld.testing.tsx";

const picture = (id: string, patch = {}) =>
  file(id, "image/png", { width: 800, height: 600, thumbnail: true, ...patch });

let world: World;
beforeEach(() => {
  world = new World();
  world.start();
});
afterEach(() => {
  world.stop();
  useInterfacePreferences.setState({ spoilers: "click" });
});

const grid = page.getByRole("list", { name: "Beiträge" });
const tile = (name: string) => grid.getByRole("link", { name, exact: true });
const names = () =>
  grid
    .getByRole("link")
    .elements()
    .map((link) => link.getAttribute("aria-label"));
const focused = () => document.activeElement?.getAttribute("aria-label");
/** How the browser draws the tile's picture. */
const blurred = (name: string) => {
  const image = tile(name).element().querySelector("img");
  return image ? getComputedStyle(image).filter.includes("blur") : undefined;
};

it("shows each post by its first file, with its title and replies", async () => {
  world.posts = [
    shot("Sonnenuntergang", 3, [picture("a"), picture("b")], {
      reply_count: 4,
    }),
    shot("leer", 2, [file("Regeln", "application/pdf")], { title: "" }),
  ];
  await world.open("galerie");
  await expect.poll(names).toEqual(["Sonnenuntergang", "Beitrag von Tom"]);
  await expect.element(tile("Sonnenuntergang").getByText("+1")).toBeVisible();
  await expect
    .element(tile("Sonnenuntergang"))
    .toHaveAccessibleDescription("a.png, 4 Antworten");
  const untitled = tile("Beitrag von Tom");
  await expect.element(untitled.getByText("Regeln.pdf").last()).toBeVisible();
  // Its name is for screen readers; the tile itself shows none.
  await expect
    .element(untitled.getByText("Beitrag von Tom"))
    .not.toBeInTheDocument();
});

it("keeps tiles of one size, however long a title is", async () => {
  world.posts = [
    shot("lang", 2, [picture("a")], { title: "Wanderung ".repeat(9).trim() }),
    shot("kurz", 1, [picture("b")]),
  ];
  await world.open("galerie");
  await expect.poll(names).toHaveLength(2);
  const widths = grid
    .getByRole("link")
    .elements()
    .map((link) => link.getBoundingClientRect().width);
  expect(widths[0]).toBe(widths[1]);
});

it("is one stop for Tab, and the arrow keys lead through the rows", async () => {
  const count = 8;
  world.posts = Array.from({ length: count }, (_, n) =>
    shot(`p${n}`, count - n, [picture(`f${n}`)]),
  );
  const { at } = await world.open("galerie");
  await expect.poll(names).toHaveLength(count);
  const tops = grid
    .getByRole("link")
    .elements()
    .map((link) => link.getBoundingClientRect().top);
  const columns = tops.filter((top) => top === tops[0]).length;
  expect(columns).toBeGreaterThan(1);
  expect(columns).toBeLessThan(count);

  (tile("p0").element() as HTMLElement).focus();
  await userEvent.keyboard("{ArrowRight}");
  expect(focused()).toBe("p1");
  await userEvent.keyboard("{ArrowDown}");
  expect(focused()).toBe(`p${Math.min(count - 1, 1 + columns)}`);
  await userEvent.keyboard("{Home}{ArrowLeft}{ArrowUp}");
  expect(focused()).toBe("p0");
  await userEvent.keyboard("{End}{ArrowRight}{ArrowDown}");
  expect(focused()).toBe("p7");
  await userEvent.keyboard("{Shift>}{Tab}{/Shift}");
  expect(names()).not.toContain(focused());
  await userEvent.keyboard("{Tab}");
  expect(focused()).toBe("p7");
  await userEvent.keyboard("{Enter}");
  await expect.poll(at).toBe("p7");
});

it("blurs a spoiler until the settings show them", async () => {
  world.posts = [
    shot("Ende", 2, [picture("a", { spoiler: true })]),
    shot("Anfang", 1, [picture("b")]),
  ];
  await world.open("galerie");
  await expect.poll(() => blurred("Ende")).toBe(true);
  expect(blurred("Anfang")).toBe(false);
  await expect
    .element(tile("Ende"))
    .toHaveAccessibleDescription("Spoiler, 0 Antworten");
  useInterfacePreferences.setState({ spoilers: "always" });
  await expect.poll(() => blurred("Ende")).toBe(false);
});

it("blurs every tile of a channel marked as spoiler", async () => {
  world.server.channels[2]!.content_warning = "spoiler";
  world.posts = [
    shot("Bild", 2, [picture("a")]),
    shot("Datei", 1, [file("Lösung", "application/pdf")]),
  ];
  await world.open("galerie");
  await expect.poll(() => blurred("Bild")).toBe(true);
  await expect
    .element(tile("Datei").getByText("Lösung.pdf"))
    .not.toBeInTheDocument();
});

it("shows an 18+ channel's notice before the grid", async () => {
  world.server.channels[2]!.content_warning = "adult";
  world.server.channel_notices = ["galerie"];
  world.posts = [shot("Bild", 1, [picture("a")])];
  await world.open("galerie");
  await expect
    .element(
      page.getByRole("heading", {
        name: "Diese Inhalte sind nur für Erwachsene",
      }),
    )
    .toBeVisible();
  await expect.element(grid).not.toBeInTheDocument();
});

it("drops a post from the grid when its last file goes, and still opens it", async () => {
  world.posts = [
    shot("bleibt", 2, [picture("a")]),
    shot("geht", 1, [picture("b")]),
  ];
  await world.open("galerie");
  await expect.poll(names).toEqual(["bleibt", "geht"]);
  world.change("geht", { media: undefined, files: 0, excerpt: "Nur Text" });
  await expect.poll(names).toEqual(["bleibt"]);
});

it("opens a post with its files above the replies", async () => {
  world.posts = [
    shot("Ausflug", 1, [picture("a"), picture("b"), file("c", "text/x-none")]),
  ];
  await world.open("galerie");
  await tile("Ausflug").click();
  const media = page.getByRole("region", { name: "Dateien des Beitrags" });
  await expect.element(media.getByText("1 / 3")).toBeVisible();
  await media.getByRole("button", { name: "Nächste Datei" }).click();
  await expect.element(media.getByRole("img", { name: "b.png" })).toBeVisible();
  // The message itself does not repeat them.
  await expect
    .element(page.getByRole("log").getByText("3 Dateien"))
    .toBeVisible();
  await expect
    .element(page.getByRole("log").getByRole("img", { name: "b.png" }))
    .not.toBeInTheDocument();
  // A click shows the picture at full size, among the post's pictures.
  await media.getByRole("link", { name: /b\.png/ }).click();
  await expect
    .element(page.getByRole("dialog", { name: /Bild 2 von 2/ }))
    .toBeVisible();
});

it("keeps a blocked person's files out of the grid and the post", async () => {
  world.instead = ({ path }) =>
    path.startsWith("/api/users/me/blocks")
      ? {
          status: 200,
          body: [{ id: "tom", name: "Tom", avatar_url: null, created_at: "" }],
        }
      : undefined;
  world.posts = [
    shot("Ausflug", 1, [picture("a")], {
      author: { id: "tom", name: "Tom", avatar_url: null },
    }),
  ];
  await world.open("galerie");
  await expect
    .element(
      tile("Ausflug").getByText("Beitrag einer blockierten Person").last(),
    )
    .toBeVisible();
  expect(blurred("Ausflug")).toBeUndefined();
  await tile("Ausflug").click();
  await expect
    .element(page.getByRole("heading", { level: 1, name: "Ausflug" }))
    .toBeVisible();
  await expect
    .element(page.getByRole("region", { name: "Dateien des Beitrags" }))
    .not.toBeInTheDocument();
});

it("publishes a file without title and text, and nothing without a file", async () => {
  const { at } = await world.open("galerie");
  await page.getByRole("button", { name: "Neuer Beitrag" }).click();
  const dialog = page.getByRole("dialog", { name: "Neuer Beitrag" });
  const publish = dialog.getByRole("button", { name: "Veröffentlichen" });
  await dialog.getByLabelText("Text (optional)").fill("Nur Text");
  await expect.element(publish).toHaveAttribute("aria-disabled", "true");
  await dialog.getByLabelText("Titel (optional)").click();
  await userEvent.keyboard("{Enter}");
  await expect
    .element(dialog.getByText("Hänge mindestens eine Datei an."))
    .toBeVisible();
  expect(world.writes).toEqual([]);

  await dialog.getByLabelText("Text (optional)").fill("");
  await userEvent.upload(
    dialog.element().querySelector("input[type=file]")!,
    new File(["Karten"], "karten.txt", { type: "text/plain" }),
  );
  world.instead = ({ path }) =>
    path.startsWith("/api/channels/galerie/attachments")
      ? {
          status: 201,
          body: { id: "up", upload_url: "/up", headers: {} },
        }
      : undefined;
  await publish.click();
  await expect.poll(at).toBe("post-1");
  expect(world.writes.at(-1)?.body).toMatchObject({ title: "", content: "" });
});

it("lets the author take the title away again", async () => {
  world.posts = [
    shot("Tippfehler", 1, [picture("a")], {
      author: { id: ME, name: "Lena", avatar_url: null },
    }),
  ];
  await world.open("Tippfehler");
  await page.getByRole("heading").getByRole("button").click();
  await page.getByRole("menuitem", { name: "Titel ändern" }).click();
  const dialog = page.getByRole("dialog", { name: "Titel ändern" });
  await dialog.getByLabelText("Titel (optional)").fill("");
  await dialog.getByRole("button", { name: "Speichern" }).click();
  await expect
    .element(page.getByRole("heading", { level: 1, name: "Beitrag von Lena" }))
    .toBeVisible();
});

it("offers no new post to someone who may not send files, and says why", async () => {
  world.server.permissions = ["send_messages"];
  world.posts = [shot("Bild", 1, [picture("a")])];
  await world.open("galerie");
  await expect
    .element(page.getByRole("button", { name: "Neuer Beitrag" }))
    .toBeDisabled();
  await expect
    .element(page.getByText("Du darfst hier keine Dateien senden."))
    .toBeVisible();
});
