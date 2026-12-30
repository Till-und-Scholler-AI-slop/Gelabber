// A post of a forum (GEL-272): a chat under its title, on the real channel
// page.
import {
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  onTestFinished,
  vi,
} from "vitest";
import { page, userEvent } from "vitest/browser";

import { clearToasts, useToasts } from "../components/toasts.ts";
import {
  accountDeleted,
  card,
  followed,
  ME,
  World,
  message,
} from "./forumWorld.testing.tsx";

let world: World;
beforeEach(() => {
  world = new World();
  world.posts = [card("frage", 1, { tag_ids: ["technik"], following: true })];
  world.start();
});
afterEach(() => world.stop());

const composer = page.getByRole("combobox", { name: /^Nachricht/ });
const openMenu = () => page.getByRole("heading").getByRole("button").click();
const openMessageMenu = async () => {
  const text = page.getByText("Text von frage");
  await expect.element(text).toBeVisible();
  await text.click({ button: "right" });
};
const item = (name: string) => page.getByRole("menuitem", { name });
const openRest = () => item("Mehr").click();
/** The menu's entries under the ones everyone has. */
const offered = () =>
  page
    .getByRole("menuitem")
    .elements()
    .map((entry) => entry.textContent)
    .slice(3);

it("shows its title, tags and messages, and leads back to the forum", async () => {
  const { at } = await world.open("frage");
  await expect
    .element(page.getByRole("heading", { level: 1, name: "frage" }))
    .toBeVisible();
  await expect.element(page.getByText("Text von frage")).toBeVisible();
  await expect.element(page.getByText(/Technik/).first()).toBeVisible();
  await expect.element(composer).toBeVisible();
  await expect.element(composer).toHaveAttribute("placeholder", "Antworten");
  await page.getByRole("link", { name: "Zurück zu hilfe" }).click();
  await expect.poll(at).toBe("hilfe");
});

it("does not show the title twice before the browser says what is on screen", async () => {
  vi.stubGlobal(
    "IntersectionObserver",
    class {
      observe() {}
      disconnect() {}
    },
  );
  onTestFinished(() => void vi.unstubAllGlobals());
  await world.open("frage");
  await expect.element(page.getByText("Text von frage")).toBeVisible();
  expect(page.getByRole("heading").getByRole("button").elements()).toHaveLength(
    1,
  );
});

describe("before the content warning of its forum is confirmed (GEL-264)", () => {
  beforeEach(() => {
    world.forum.content_warning = "spoiler";
    world.server.channel_notices = ["hilfe"];
    world.change("frage", { title: "Snape stirbt" });
    const { forum_id: channel_id, ...row } = followed(world.posts[0]!, 0);
    world.rows = [
      {
        ...row,
        channel_id: channel_id!,
        title: undefined,
        following: undefined,
        content_hidden: true,
      },
    ];
  });

  it("names the window by the forum alone", async () => {
    await world.open("frage");
    await expect
      .element(
        page.getByRole("heading", { name: "Dieser Kanal enthält Spoiler" }),
      )
      .toBeVisible();
    await expect.poll(() => document.title).toContain("hilfe · Runde");
    expect(document.title).not.toContain("Snape stirbt");
  });

  it.each([
    ["hilfe", "hilfe"],
    ["galerie", "hilfe › Snape stirbt"],
  ])(
    "names a message forwarded from the forum %s: %s",
    async (forum_id, named) => {
      const [post] = world.posts;
      world.instead = ({ path }) =>
        path === "/api/channels/allgemein/messages"
          ? {
              status: 200,
              body: {
                messages: [
                  message({
                    author: post!.author,
                    content: "Schau mal",
                    created_at: post!.created_at,
                    forward: {
                      created_at: post!.created_at,
                      origin: {
                        server_id: "s1",
                        channel_id: "frage",
                        channel_name: "Snape stirbt",
                        forum_name: "hilfe",
                        forum_id,
                        message_id: "frage-1",
                      },
                    },
                  }),
                ],
                has_more: false,
              },
            }
          : undefined;
      await world.open("allgemein");
      await expect
        .element(page.getByText(new RegExp(`^Weitergeleitet · ${named} · \\d`)))
        .toBeVisible();
    },
  );
});

it("reads again only what shows when posts change", async () => {
  world.posts = [...world.posts, card("andere", 2, { following: true })];
  await world.open("frage");
  await expect.element(composer).toBeVisible();
  world.change("andere", { title: "Andere Frage" });
  world.change("frage", { title: "Neue Frage" });
  await expect
    .element(page.getByRole("heading", { level: 1, name: "Neue Frage" }))
    .toBeVisible();
  expect(world.reads).not.toContain("/posts/andere");
});

it("closes the search when the hit is the post that is open", async () => {
  world.instead = ({ path }) =>
    path.endsWith("/messages/search")
      ? {
          status: 200,
          body: {
            messages: [],
            has_more: false,
            total: 0,
            matched: [],
            posts: world.posts,
            places: {},
          },
        }
      : undefined;
  const { at } = await world.open("frage");
  await page.getByRole("button", { name: "Suche", exact: true }).click();
  const search = page.getByRole("searchbox");
  await search.fill("frage");
  await page
    .getByRole("region", { name: "Beiträge" })
    .getByRole("button", { name: /frage/ })
    .click();
  await expect.element(search).not.toBeInTheDocument();
  await expect.element(composer).toBeVisible();
  expect(at()).toBe("frage");
});

it("follows and stops following", async () => {
  await world.open("frage");
  await openMenu();
  await item("Nicht mehr folgen").click();
  await openMenu();
  await item("Folgen").click();
  await openMenu();
  await expect.element(item("Nicht mehr folgen")).toBeVisible();
  expect(world.writes.map(({ call }) => call)).toEqual([
    "DELETE /posts/frage/follow",
    "PUT /posts/frage/follow",
  ]);
});

describe("a closed post", () => {
  it("takes no replies and says so, also when it is closed meanwhile", async () => {
    await world.open("frage");
    await expect.element(composer).toBeVisible();
    world.change("frage", { closed: true });
    await expect
      .element(page.getByText("Dieser Beitrag ist geschlossen."))
      .toBeVisible();
    await expect.element(composer).not.toBeInTheDocument();
    await expect.element(page.getByText("Text von frage")).toBeVisible();
    expect(
      page.getByRole("button", { name: "Wieder öffnen" }).query(),
    ).toBeNull();
  });

  it("still lets authors edit and delete their messages", async () => {
    world.change("frage", {
      closed: true,
      author: { id: ME, name: "Lena", avatar_url: null },
    });
    await world.open("frage");
    await openMessageMenu();
    await expect.element(item("Bearbeiten")).toBeVisible();
    await expect.element(item("Löschen")).toBeVisible();
    await expect.element(item("Antworten")).not.toBeInTheDocument();
    await item("Bearbeiten").click();
    await page
      .getByRole("combobox", { name: "Nachricht bearbeiten" })
      .fill("Neuer Text");
    await userEvent.keyboard("{Enter}");
    await expect.element(page.getByText("Neuer Text")).toBeVisible();
    await expect
      .element(page.getByRole("combobox", { name: "Nachricht bearbeiten" }))
      .not.toBeInTheDocument();
    expect(world.writes.map(({ call }) => call)).toEqual([
      "PATCH /messages/frage-1",
    ]);
  });

  it("offers no mention, which would go into its composer", async () => {
    await world.open("frage");
    const author = page.getByRole("button", { name: "Tom", exact: true });
    await author.first().click({ button: "right" });
    await expect.element(item("Erwähnen")).toBeVisible();
    await userEvent.keyboard("{Escape}");
    world.change("frage", { closed: true });
    await expect
      .element(page.getByText("Dieser Beitrag ist geschlossen."))
      .toBeVisible();
    await author.first().click({ button: "right" });
    await expect.element(item("Profil")).toBeVisible();
    await expect.element(item("Erwähnen")).not.toBeInTheDocument();
  });

  it("is opened again by a moderator", async () => {
    world.allow("manage_messages");
    world.change("frage", { closed: true });
    await world.open("frage");
    await page.getByRole("button", { name: "Wieder öffnen" }).click();
    await expect.element(composer).toBeVisible();
    expect(world.writes).toEqual([
      { call: "PATCH /posts/frage", body: { closed: false } },
    ]);
  });
});

it("is marked unread only by someone who follows it", async () => {
  await world.open("frage");
  await openMessageMenu();
  await openRest();
  await expect.element(item("Als ungelesen markieren")).toBeVisible();
  // From the entries behind "Mehr" back to the first, and out.
  await userEvent.keyboard("{Escape}");
  await userEvent.keyboard("{Escape}");
  world.change("frage", { following: false });
  await openMessageMenu();
  await expect.element(item("Link kopieren")).toBeVisible();
  await expect.element(item("Als ungelesen markieren")).not.toBeInTheDocument();
});

it("loses the messages of a deleted account", async () => {
  await world.open("frage");
  await expect.element(page.getByText("Text von frage")).toBeVisible();
  world.says(accountDeleted("tom"));
  await expect
    .element(page.getByText("Text von frage"))
    .not.toBeInTheDocument();
  await expect
    .element(page.getByRole("heading", { level: 1, name: "frage" }))
    .toBeVisible();
});

describe("the menu", () => {
  it("offers a reader what concerns only them", async () => {
    world.rows = [followed(world.posts[0]!, 0)];
    await world.open("frage");
    await openMenu();
    await expect.element(item("Nicht mehr folgen")).toBeVisible();
    await expect.element(item("Link kopieren")).toBeVisible();
    await expect.element(item("Als gelesen markieren")).toBeDisabled();
    expect(offered()).toEqual([]);
  });

  it("says so when the post could not be marked read", async () => {
    world.rows = [followed(world.posts[0]!, 2)];
    world.instead = ({ path }) =>
      path === "/api/channels/frage/read"
        ? { status: 500, body: { error: "internal" } }
        : undefined;
    // In the background: the post marks nothing read by itself.
    const focus = vi.spyOn(document, "hasFocus").mockReturnValue(false);
    await world.open("frage");
    await openMenu();
    await item("Als gelesen markieren").click();
    await expect
      .poll(() => useToasts.getState().toasts.map(({ message }) => message))
      .toEqual(["Nicht als gelesen markiert. Etwas ist schiefgelaufen."]);
    clearToasts();
    focus.mockRestore();
  });

  it("lets the author change title and tags", async () => {
    world.change("frage", {
      author: { id: ME, name: "Lena", avatar_url: null },
    });
    await world.open("frage");
    await openMenu();
    await expect.element(item("Titel ändern")).toBeVisible();
    expect(offered()).toEqual(["Titel ändern", "Tags ändern"]);

    await item("Titel ändern").click();
    const title = page.getByRole("textbox", { name: "Titel" });
    // Not in the heading, which goes when the list scrolls.
    expect(title.element().closest("h1")).toBeNull();
    const save = page.getByRole("button", { name: "Speichern" });
    await title.fill(" ");
    await expect.element(save).toHaveAttribute("aria-disabled", "true");
    // Enter says what is missing.
    await userEvent.keyboard("{Enter}");
    await expect.element(title).toHaveAttribute("aria-invalid", "true");
    await title.fill("Neue Frage");
    await save.click();
    await expect
      .element(page.getByRole("heading", { level: 1, name: "Neue Frage" }))
      .toBeVisible();

    await openMenu();
    await item("Tags ändern").click();
    const dialog = page.getByRole("dialog", { name: "Tags ändern" });
    await dialog.getByRole("button", { name: "Technik" }).click();
    await dialog.getByRole("button", { name: "Regeln" }).click();
    await dialog.getByRole("button", { name: "Speichern" }).click();
    await expect.element(dialog).not.toBeInTheDocument();
    expect(world.writes).toEqual([
      { call: "PATCH /posts/frage", body: { title: "Neue Frage" } },
      { call: "PATCH /posts/frage", body: { tag_ids: ["regeln"] } },
    ]);
  });

  it("saves tags without one that is deleted meanwhile", async () => {
    world.allow("manage_messages");
    await world.open("frage");
    await openMenu();
    await item("Tags ändern").click();
    const dialog = page.getByRole("dialog", { name: "Tags ändern" });
    await dialog.getByRole("button", { name: "Regeln" }).click();
    world.dropTag("technik");
    await expect
      .element(dialog.getByRole("button", { name: "Technik" }))
      .not.toBeInTheDocument();
    await dialog.getByRole("button", { name: "Speichern" }).click();
    await expect.element(dialog).not.toBeInTheDocument();
    expect(world.writes).toEqual([
      { call: "PATCH /posts/frage", body: { tag_ids: ["regeln"] } },
    ]);
  });

  it("drops a tag from the dialog once the server refused it as deleted", async () => {
    world.allow("manage_messages");
    world.change("frage", { tag_ids: ["technik"] });
    await world.open("frage");
    await openMenu();
    await item("Tags ändern").click();
    const dialog = page.getByRole("dialog", { name: "Tags ändern" });
    await dialog.getByRole("button", { name: "Regeln" }).click();
    world.forum.tags = world.forum.tags?.filter(({ id }) => id !== "technik");
    world.instead = ({ method }) =>
      method === "PATCH"
        ? {
            status: 422,
            body: {
              error: "validation_failed",
              message: "",
              fields: { tag_ids: "invalid" },
            },
          }
        : undefined;
    const save = dialog.getByRole("button", { name: "Speichern" });
    await save.click();
    await expect
      .element(dialog.getByText("Ein gewählter Tag wurde inzwischen gelöscht."))
      .toBeVisible();
    world.instead = () => undefined;
    await save.click();
    await expect.element(dialog).not.toBeInTheDocument();
    expect(world.writes.at(-1)?.body).toEqual({ tag_ids: ["regeln"] });
  });

  it("gives each right its own actions", async () => {
    world.allow("pin_messages");
    await world.open("frage");
    await openMenu();
    await expect.element(item("Beitrag anpinnen")).toBeVisible();
    expect(offered()).toEqual(["Beitrag anpinnen"]);
  });

  it("lets a moderator retag, close and delete, but not retitle", async () => {
    world.allow("manage_messages");
    await world.open("frage");
    await openMenu();
    await expect.element(item("Beitrag schließen")).toBeVisible();
    expect(offered()).toEqual(
      expect.arrayContaining([
        "Tags ändern",
        "Beitrag schließen",
        "Beitrag löschen",
      ]),
    );
    expect(offered()).not.toContain("Titel ändern");
  });

  it("says that a forum has no room for another pin", async () => {
    world.allow("pin_messages");
    world.instead = ({ method }) =>
      method === "PATCH"
        ? { status: 409, body: { error: "pins_full", message: "" } }
        : undefined;
    await world.open("frage");
    await openMenu();
    await item("Beitrag anpinnen").click();
    await expect
      .element(page.getByText("Höchstens 50 angepinnt. Pinne zuerst einen ab."))
      .toBeVisible();
  });
});

describe("a post that goes away", () => {
  it("leads to the forum when someone deletes it, and says so", async () => {
    const { at } = await world.open("frage");
    await expect.element(composer).toBeVisible();
    world.drop("frage");
    await expect.poll(at).toBe("hilfe");
    await expect
      .element(page.getByText("Der Beitrag „frage“ wurde gelöscht."))
      .toBeVisible();
    await expect
      .element(page.getByRole("heading", { name: "Noch keine Beiträge." }))
      .toBeVisible();
  });

  it("asks before a moderator deletes it", async () => {
    world.allow("manage_messages");
    const { at } = await world.open("frage");
    await openMenu();
    await item("Beitrag löschen").click();
    await expect
      .element(page.getByText("Löscht auch alle Antworten."))
      .toBeVisible();
    expect(world.writes).toEqual([]);
    await page
      .getByRole("alertdialog")
      .getByRole("button", { name: "Beitrag löschen" })
      .click();
    await expect.poll(at).toBe("hilfe");
    expect(world.writes).toEqual([
      { call: "DELETE /posts/frage", body: undefined },
    ]);
  });

  it("opens the first channel for the address of a post that never was", async () => {
    const { at } = await world.open("nie");
    await expect.poll(at).toBe("allgemein");
  });
});
