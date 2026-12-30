// "Neuer Beitrag" (GEL-272), from the forum's page.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";

import { noisePicture } from "../messages/noisePicture.testing.ts";
import { card, member, World } from "./forumWorld.testing.tsx";
import type { NewPost } from "./types.ts";

let world: World;
beforeEach(() => {
  world = new World();
  world.posts = [card("frage", 1)];
  world.start();
});
afterEach(() => world.stop());

const dialog = page.getByRole("dialog", { name: "Neuer Beitrag" });
const title = dialog.getByRole("textbox", { name: "Titel" });
const text = dialog.getByLabelText("Text", { exact: true });
const publish = dialog.getByRole("button", { name: "Veröffentlichen" });
const fileInput = () => dialog.element().querySelector("input[type=file]")!;

async function open() {
  const forum = await world.open("hilfe");
  await page.getByRole("button", { name: "Neuer Beitrag" }).click();
  await expect.element(title).toBeVisible();
  return forum;
}

afterEach(() => void vi.restoreAllMocks());

it("shows the guideline and opens the post it made", async () => {
  const { at } = await open();
  await expect.element(dialog.getByText("Eine Frage je Beitrag")).toBeVisible();
  await title.fill("Wer hat Zeit?");
  await text.fill("Am Samstag");
  await dialog.getByRole("button", { name: "Regeln" }).click();
  await publish.click();
  await expect.poll(at).toBe("post-1");
  await expect
    .element(page.getByRole("heading", { level: 1, name: "Wer hat Zeit?" }))
    .toBeVisible();
  expect(world.writes).toEqual([
    {
      call: "POST /channels/hilfe/posts",
      body: expect.objectContaining({
        title: "Wer hat Zeit?",
        content: "Am Samstag",
        tag_ids: ["regeln"],
        attachment_ids: [],
      }) as unknown,
    },
  ]);
});

it("needs a title and a text or a file", async () => {
  await open();
  await expect.element(publish).toHaveAttribute("aria-disabled", "true");
  // Enter says what is missing.
  await title.click();
  await userEvent.keyboard("{Enter}");
  await expect.element(title).toHaveAttribute("aria-invalid", "true");
  await expect
    .element(dialog.getByText("Schreib einen Text oder hänge eine Datei an."))
    .toBeVisible();
  expect(world.writes).toEqual([]);
});

it("needs a tag only where the forum asks for one", async () => {
  world.forum.require_tag = true;
  const { at } = await open();
  const tags = dialog.getByRole("group", { name: "Tags" });
  await expect
    .element(tags)
    .toHaveAccessibleDescription("Wähle mindestens einen Tag.");
  await title.fill("Wer hat Zeit?");
  await text.fill("Am Samstag");
  await expect.element(publish).toHaveAttribute("aria-disabled", "true");
  await title.click();
  await userEvent.keyboard("{Enter}");
  await expect
    .element(dialog.getByText("Wähle mindestens einen Tag."))
    .toHaveClass("ui-field-error");
  expect(world.writes).toEqual([]);
  await tags.getByRole("button", { name: "Technik" }).click();
  await publish.click();
  await expect.poll(at).toBe("post-1");
});

it("publishes without a chosen tag that is deleted meanwhile", async () => {
  const { at } = await open();
  await title.fill("Wer hat Zeit?");
  await text.fill("Am Samstag");
  const tag = (name: string) => dialog.getByRole("button", { name });
  await tag("Technik").click();
  await tag("Regeln").click();
  world.dropTag("technik");
  await expect.element(tag("Technik")).not.toBeInTheDocument();
  await publish.click();
  await expect.poll(at).toBe("post-1");
  expect(world.writes.at(-1)?.body).toMatchObject({ tag_ids: ["regeln"] });
});

// The news of the deletion has not come yet, or got lost.
it("leaves a tag out of the next try once the server refused it as deleted", async () => {
  const { at } = await open();
  await title.fill("Wer hat Zeit?");
  await text.fill("Am Samstag");
  const tag = (name: string) => dialog.getByRole("button", { name });
  await tag("Technik").click();
  await tag("Regeln").click();
  world.forum.tags = world.forum.tags?.filter(({ id }) => id !== "technik");
  world.instead = ({ method }, body) =>
    method === "POST" && (body as NewPost).tag_ids.includes("technik")
      ? {
          status: 422,
          body: {
            error: "validation_failed",
            message: "",
            fields: { tag_ids: "invalid" },
          },
        }
      : undefined;
  await publish.click();
  await expect
    .element(dialog.getByRole("group", { name: "Tags" }))
    .toHaveAccessibleDescription(
      "Ein gewählter Tag wurde inzwischen gelöscht.",
    );
  await expect.element(tag("Technik")).not.toBeInTheDocument();
  await publish.click();
  await expect.poll(at).toBe("post-1");
  expect(world.writes.at(-1)?.body).toMatchObject({ tag_ids: ["regeln"] });
});

it("says so when the server refuses the files as a whole", async () => {
  await open();
  await title.fill("Eins");
  await userEvent.upload(
    fileInput(),
    new File(["Karten"], "karten.txt", { type: "text/plain" }),
  );
  world.instead = ({ path }) =>
    path.startsWith("/api/channels/hilfe/attachments")
      ? {
          status: 422,
          body: {
            error: "validation_failed",
            message: "",
            fields: { attachment_ids: "invalid" },
          },
        }
      : undefined;
  await publish.click();
  await expect
    .element(dialog.getByRole("alert"))
    .toHaveTextContent("Datei nicht hochgeladen.");
  await expect.element(title).toHaveValue("Eins");
});

it.each([
  [{ size: "too_long" }, "Die Datei ist zu groß (max. 25 MB)."],
  [{ filename: "invalid" }, "Dateiname: ungültige Angabe."],
  [{ attachment_ids: "too_long" }, "Höchstens 10 Dateien pro Nachricht."],
])("says what the server has against a file: %o", async (fields, said) => {
  await open();
  await title.fill("Eins");
  await userEvent.upload(
    fileInput(),
    new File(["Karten"], "karten.txt", { type: "text/plain" }),
  );
  world.instead = ({ path }) =>
    path.startsWith("/api/channels/hilfe/attachments")
      ? {
          status: 422,
          body: { error: "validation_failed", message: "", fields },
        }
      : undefined;
  await publish.click();
  await expect.element(dialog.getByRole("alert")).toHaveTextContent(said);
});

it("makes one post when the answer was lost and it is sent again", async () => {
  const { at } = await open();
  await title.fill("Einmal");
  await text.fill("Nur einmal");
  let lost = 0;
  const nonces: string[] = [];
  world.instead = ({ method, path }, body) => {
    if (method !== "POST" || !path.endsWith("/posts")) return undefined;
    nonces.push((body as NewPost).nonce);
    return lost++ === 0 ? "lost" : undefined;
  };
  await publish.click();
  await expect.element(dialog.getByRole("alert")).toBeVisible();
  await expect.element(text).toHaveValue("Nur einmal");
  await publish.click();
  await expect.poll(at).toBe("post-1");
  expect(nonces).toHaveLength(2);
  expect(new Set(nonces).size).toBe(1);
});

it("sends a changed post as a new one", async () => {
  await open();
  await title.fill("Eins");
  await text.fill("Text");
  const nonces: string[] = [];
  world.instead = ({ method, path }, body) => {
    if (method !== "POST" || !path.endsWith("/posts")) return undefined;
    nonces.push((body as NewPost).nonce);
    return "lost";
  };
  await publish.click();
  await expect.poll(() => nonces.length).toBe(1);
  await expect.element(publish).toBeEnabled();
  await title.fill("Zwei");
  await publish.click();
  await expect.poll(() => new Set(nonces).size).toBe(2);
});

it("shows what the server says about a field", async () => {
  world.instead = ({ method, path }) =>
    method === "POST" && path.endsWith("/posts")
      ? {
          status: 422,
          body: {
            error: "validation_failed",
            message: "",
            fields: { tag_ids: "required" },
          },
        }
      : undefined;
  await open();
  await title.fill("Eins");
  await text.fill("Text");
  await publish.click();
  await expect
    .element(dialog.getByRole("group", { name: "Tags" }))
    .toHaveAccessibleDescription(/.+/);
});

it("asks before it drops what was written", async () => {
  await open();
  await title.fill("Halb fertig");
  await userEvent.keyboard("{Escape}");
  await expect.element(page.getByRole("alertdialog")).toBeVisible();
  await expect.element(title).toHaveValue("Halb fertig");
  await page.getByRole("button", { name: "Verwerfen" }).click();
  await expect.element(dialog).not.toBeInTheDocument();
});

it("turns a picture before it is published", async () => {
  await open();
  await userEvent.upload(fileInput(), await noisePicture(80, 40));
  const picture = dialog.getByRole("button", {
    name: "Bild bearbeiten: foto.png",
  });
  await picture.click();
  const editor = page.getByRole("dialog", { name: "Bild bearbeiten" });
  await editor.getByRole("button", { name: "Um 90° drehen" }).click();
  // A frame can come while the editor still keeps the focus from the page.
  vi.spyOn(window, "requestAnimationFrame").mockImplementation((frame) => {
    frame(performance.now());
    return 0;
  });
  await editor.getByRole("button", { name: "Anwenden" }).click();
  await expect.element(editor).not.toBeInTheDocument();
  await expect.element(text).toHaveFocus();
  await expect
    .poll(() => {
      const shown = picture.element().querySelector("img")!;
      return [shown.naturalWidth, shown.naturalHeight];
    })
    .toEqual([40, 80]);
});

describe("@everyone in a large server", () => {
  const question = dialog.getByText("Das benachrichtigt 26 Personen.");
  beforeEach(() => {
    world.allow("mention_everyone");
    world.server.member_permissions.push("view_channels");
    for (let n = 1; n <= 25; n++)
      world.server.members.push(member(`p${n}`, `P${n}`));
  });

  it("asks before it publishes, and publishes once confirmed", async () => {
    const { at } = await open();
    await title.fill("Essen");
    await text.fill("Es gibt Suppe @everyone");
    await publish.click();
    await expect.element(question).toBeVisible();
    expect(world.writes).toEqual([]);
    await userEvent.keyboard("{Enter}");
    await expect.poll(at).toBe("post-1");
    expect(world.writes).toHaveLength(1);
  });

  it("goes back to the text with “Bearbeiten” and Escape, or an edit", async () => {
    await open();
    await title.fill("Essen");
    await text.fill("Es gibt Suppe @everyone");
    await publish.click();
    await dialog.getByRole("button", { name: "Bearbeiten" }).click();
    await expect.element(question).not.toBeInTheDocument();
    await expect.element(text).toHaveFocus();
    await publish.click();
    await expect.element(question).toBeVisible();
    await userEvent.keyboard("{Escape}");
    await expect.element(question).not.toBeInTheDocument();
    await expect.element(page.getByRole("alertdialog")).not.toBeInTheDocument();
    await publish.click();
    await expect.element(question).toBeVisible();
    await text.fill("Es gibt Suppe");
    await expect.element(question).not.toBeInTheDocument();
    expect(world.writes).toEqual([]);
  });
});
