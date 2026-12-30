// The list of a forum's posts (GEL-272) on the real channel page.
import { afterEach, beforeEach, expect, it, onTestFinished, vi } from "vitest";
import { page, userEvent } from "vitest/browser";

import {
  accountDeleted,
  card,
  followed,
  World,
  message,
} from "./forumWorld.testing.tsx";
import type { PostCard } from "./types.ts";

let world: World;
beforeEach(() => {
  world = new World();
  world.start();
});
afterEach(() => world.stop());

const list = page.getByRole("list", { name: "Beiträge" });
const openSearch = () =>
  page.getByRole("button", { name: "Suche", exact: true }).click();
/** The posts as listed, by their titles. */
const listed = () =>
  list
    .getByRole("link")
    .elements()
    .map((link) => link.querySelector(".forum-card__title")?.textContent);

it("lists the pinned posts, then the last active ones", async () => {
  world.posts = [
    card("alt", 1),
    card("angepinnt", 0, { pinned: true }),
    card("frisch", 3),
    card("mittel", 2),
  ];
  await world.open("hilfe");
  await expect.poll(listed).toEqual(["angepinnt", "frisch", "mittel", "alt"]);
  await expect
    .element(page.getByRole("heading", { name: "hilfe" }))
    .toBeVisible();
});

it("says on a card who asked what, where it stands and what is unread", async () => {
  const post = card("frage", 1, {
    title: "Wie viele Karten?",
    excerpt: "Es sind **fünf**",
    tag_ids: ["technik", "weg"],
    reply_count: 1000,
    closed: true,
    pinned: true,
    following: true,
  });
  world.posts = [post, card("viele", 0, { reply_count: 1000 })];
  world.rows = [followed(post, 3)];
  await world.open("hilfe");
  const link = list.getByRole("link", { name: "Wie viele Karten?" });
  await expect.element(link).toBeVisible();
  await expect
    .element(link)
    .toHaveAccessibleDescription(
      /^Angepinnt Geschlossen Tom: Es sind fünf .* 3 ungelesene Antworten$/,
    );
  await expect.element(link.getByText("Tom: Es sind fünf")).toBeVisible();
  await expect.element(link.getByText(/Technik/)).toBeVisible();
  for (const name of ["Angepinnt", "Geschlossen", "3 ungelesene Antworten"])
    await expect.element(link.getByRole("img", { name })).toBeVisible();
  await expect
    .element(list.getByRole("link", { name: "viele" }))
    .toHaveAccessibleDescription(/ 999\+ Antworten$/);
});

it("opens a post with the keyboard", async () => {
  world.posts = [card("frage", 1)];
  const { at } = await world.open("hilfe");
  const link = list.getByRole("link", { name: "frage" });
  await expect.element(link).toBeVisible();
  (link.element() as HTMLElement).focus();
  await userEvent.keyboard("{Enter}");
  await expect.poll(at).toBe("frage");
});

it("sorts by the newest post and keeps that for the next visit", async () => {
  world.posts = [
    card("neu", 2),
    card("wieder", 0, { last_activity_at: "2026-12-20T12:00:00Z" }),
  ];
  await world.open("hilfe");
  await expect.poll(listed).toEqual(["wieder", "neu"]);
  await page.getByRole("button", { name: /^Sortieren/ }).click();
  await page.getByRole("menuitemradio", { name: "Neueste" }).click();
  await expect.poll(listed).toEqual(["neu", "wieder"]);
  await expect
    .element(page.getByRole("button", { name: "Sortieren: Neueste" }))
    .toBeVisible();
  expect(Object.values(localStorage).join()).toContain("newest");
});

it("filters by tags: a post with any of the chosen ones stays", async () => {
  world.posts = [
    card("beides", 4, { tag_ids: ["technik", "regeln"] }),
    card("technisch", 3, { tag_ids: ["technik"] }),
    card("regel", 2, { tag_ids: ["regeln"] }),
    card("ohne", 1),
  ];
  await world.open("hilfe");
  const tag = (name: string) => page.getByRole("button", { name, exact: true });
  await tag("Regeln").click();
  await expect.poll(listed).toEqual(["beides", "regel"]);
  await expect.element(tag("Regeln")).toHaveAttribute("aria-pressed", "true");
  await tag("Technik").click();
  await expect.poll(listed).toEqual(["beides", "technisch", "regel"]);
  await tag("Technik").click();
  await tag("Regeln").click();
  await expect.poll(listed).toHaveLength(4);
});

it("keeps the chosen tags while a post is open", async () => {
  world.posts = [card("regel", 2, { tag_ids: ["regeln"] }), card("ohne", 1)];
  await world.open("hilfe");
  await page.getByRole("button", { name: "Regeln", exact: true }).click();
  await expect.poll(listed).toEqual(["regel"]);
  await list.getByRole("link", { name: "regel" }).click();
  await page.getByRole("link", { name: "Zurück zu hilfe" }).click();
  await expect
    .element(page.getByRole("button", { name: "Regeln", exact: true }))
    .toHaveAttribute("aria-pressed", "true");
  await expect.poll(listed).toEqual(["regel"]);
});

it("stands where it was left when a post leads back to it", async () => {
  world.posts = Array.from({ length: 20 }, (_, n) => card(`p${n}`, n));
  await world.open("hilfe");
  // Tests have no Tailwind utilities, which give the list the page's height.
  const scroller = () => list.element().closest<HTMLElement>(".forum-list")!;
  await expect.poll(listed).toHaveLength(20);
  const style = document.createElement("style");
  style.textContent = ".forum-list { flex: none; height: 300px }";
  scroller().ownerDocument.body.append(style);
  onTestFinished(() => style.remove());

  scroller().scrollTop = 400;
  await list.getByRole("link", { name: "p10", exact: true }).click();
  await page.getByRole("link", { name: "Zurück zu hilfe" }).click();
  await expect.poll(listed).toHaveLength(20);
  expect(scroller().scrollTop).toBeGreaterThan(200);
});

it("says so when no post has the chosen tags", async () => {
  world.posts = [card("ohne", 1)];
  await world.open("hilfe");
  await page.getByRole("button", { name: "Regeln", exact: true }).click();
  await expect
    .element(
      page.getByRole("heading", { name: "Keine Beiträge mit diesen Tags." }),
    )
    .toBeVisible();
});

it("offers the first post in an empty forum", async () => {
  await world.open("hilfe");
  await expect
    .element(page.getByRole("heading", { name: "Noch keine Beiträge." }))
    .toBeVisible();
  await page.getByRole("button", { name: "Neuer Beitrag" }).click();
  await expect
    .element(page.getByRole("dialog", { name: "Neuer Beitrag" }))
    .toBeVisible();
});

it("offers no new post to someone who may not write, and says why", async () => {
  world.server.permissions = [];
  world.posts = [card("frage", 1)];
  await world.open("hilfe");
  await expect
    .element(page.getByRole("button", { name: "Neuer Beitrag" }))
    .toBeDisabled();
  await expect
    .element(page.getByText("Du kannst hier nicht schreiben."))
    .toBeVisible();
});

it("loads older posts on demand", async () => {
  world.pageSize = 2;
  world.posts = [card("a", 3), card("b", 2), card("c", 1)];
  await world.open("hilfe");
  await expect.poll(listed).toEqual(["a", "b"]);
  const more = page.getByRole("button", { name: "Weitere Beiträge laden" });
  await more.click();
  await expect.poll(listed).toEqual(["a", "b", "c"]);
  await expect.element(more).not.toBeInTheDocument();
});

it("keeps what others post and delete while older posts load", async () => {
  world.pageSize = 2;
  world.posts = [card("a", 4), card("b", 3), card("c", 2), card("d", 1)];
  await world.open("hilfe");
  await expect.poll(listed).toEqual(["a", "b"]);
  let arrive = () => {};
  world.late = ({ search }) =>
    search.has("before")
      ? new Promise((resolve) => (arrive = resolve))
      : undefined;
  await page.getByRole("button", { name: "Weitere Beiträge laden" }).click();
  world.posts = [...world.posts, card("neu", 5)];
  world.change("neu", {});
  world.drop("b");
  world.drop("d");
  await expect.poll(listed).toEqual(["neu", "a"]);
  arrive();
  await expect.poll(listed).toEqual(["neu", "a", "c"]);
});

it("says that the posts could not be loaded, and tries again", async () => {
  world.posts = [card("frage", 1)];
  world.instead = ({ path }) =>
    path.endsWith("/hilfe/posts") ? "lost" : undefined;
  await world.open("hilfe");
  await expect.element(page.getByText("Beiträge nicht geladen.")).toBeVisible();
  world.instead = () => undefined;
  await page.getByRole("button", { name: "Erneut versuchen" }).click();
  await expect.poll(listed).toEqual(["frage"]);
});

it("counts the unread replies of followed posts at the forum, as they come and are read", async () => {
  const post = card("frage", 1, { following: true });
  world.posts = [post, card("fremd", 2, { unread_count: 7 })];
  world.rows = [followed(post, 1)];
  await world.open("hilfe");
  const count = page.getByTestId("forum-badge");
  await expect.element(count).toHaveTextContent("1");

  // Followed elsewhere, or a reply came: the server says to ask again.
  world.rows = [followed(post, 3)];
  world.says({ op: "fp" });
  await expect.element(count).toHaveTextContent("3");
  await expect
    .element(list.getByRole("img", { name: "3 ungelesene Antworten" }))
    .toBeVisible();

  world.rows = [followed(post, 0)];
  world.says({ op: "fp" });
  await expect.element(count).toHaveTextContent("0");
  await expect
    .element(list.getByRole("img", { name: /ungelesene/ }))
    .not.toBeInTheDocument();
});

it("keeps the server's overview from saying that nothing is there", async () => {
  // Alone in the server: the hint shows while nothing else waits.
  world.server.members = world.server.members.slice(0, 1);
  world.allow("create_invites");
  const post = card("frage", 1, { following: true });
  world.rows = [followed(post, 1)];
  await world.open(null);
  await expect.element(page.getByTestId("forum-badge")).toHaveTextContent("1");
  const alone = page.getByText("Noch keine weiteren Mitglieder.");
  await expect
    .element(page.getByRole("heading", { name: /Lena/ }))
    .toBeVisible();
  await expect.element(alone).not.toBeInTheDocument();
  world.rows = [followed(post, 0)];
  world.says({ op: "fp" });
  await expect.element(alone).toBeVisible();
});

/** Answers the server's search for "karten" with `posts` and one message of
 * the post `title`. */
function answerSearch(posts: () => PostCard[], title: string) {
  world.instead = ({ path }) =>
    path === "/api/servers/s1/messages/search"
      ? {
          status: 200,
          body: {
            messages: [
              message({ channel_id: "frage", content: "Fünf Karten" }),
            ],
            has_more: false,
            total: 1,
            matched: ["karten"],
            posts: posts(),
            places: { frage: { forum_id: "hilfe", title } },
          },
        }
      : undefined;
}

it("searches the forum: posts by their title, and messages with their post", async () => {
  world.posts = [card("frage", 1), card("karten", 2)];
  answerSearch(() => [world.posts[1]], "Wie viele?");
  const { at } = await world.open("hilfe");
  await openSearch();
  await page
    .getByRole("searchbox", { name: "Auf diesem Server suchen" })
    .fill("karten");
  await expect.element(page.getByText("2 Treffer")).toBeVisible();
  await expect
    .element(page.getByRole("button", { name: /hilfe › Wie viele\?.*Fünf/ }))
    .toBeVisible();
  await page
    .getByRole("region", { name: "Beiträge" })
    .getByRole("button", { name: /karten/ })
    .click();
  await expect.poll(at).toBe("karten");
});

// GEL-1010: only a pause in typing waits.
it("searches at once on Enter, and only once", async () => {
  await world.open("hilfe");
  const asked: string[] = [];
  world.instead = ({ path, search }) => {
    if (path.endsWith("/messages/search")) asked.push(search.get("q") ?? "");
    return undefined;
  };
  await openSearch();
  const field = page.getByRole("searchbox");
  await expect.element(field).toBeVisible();
  const input = field.element() as HTMLInputElement;
  const enter = (init: KeyboardEventInit = {}) =>
    input.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", bubbles: true, ...init }),
    );
  // Not `fill`: Vitest moves the fake clock on while that is under way.
  const type = (text: string) => {
    input.focus();
    input.select();
    document.execCommand("insertText", false, text);
  };
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  onTestFinished(() => void vi.useRealTimers());
  /** Lets `ms` pass, and the page draw what came of it. */
  const pass = async (ms: number) => {
    await vi.advanceTimersByTimeAsync(ms);
    for (let frame = 0; frame < 3; frame++)
      await new Promise((resolve) => requestAnimationFrame(resolve));
  };

  enter();
  type("karten");
  enter({ isComposing: true });
  await pass(200);
  expect(asked).toEqual([]);
  enter();
  await pass(0);
  expect(asked).toEqual(["karten"]);
  enter();
  await pass(1_000);
  enter();
  await pass(1_000);
  expect(asked).toEqual(["karten"]);

  // Typing on waits again, and does not go back to an older text.
  type("karten fünf");
  await pass(249);
  expect(asked).toEqual(["karten"]);
  await pass(1);
  expect(asked).toEqual(["karten", "karten fünf"]);
});

// GEL-264: someone wrote the titles, so they are content too.
it("finds no post by its title in a forum whose content warning is not confirmed", async () => {
  world.forum.content_warning = "spoiler";
  world.server.channel_notices = ["hilfe"];
  const found = [
    card("Karten sterben", 1),
    card("Karten kaufen", 2, { forum_id: "galerie" }),
  ];
  answerSearch(() => found, "Wer stirbt?");
  await world.open("galerie");
  await openSearch();
  await page
    .getByRole("searchbox", { name: "Auf diesem Server suchen" })
    .fill("karten");
  await expect
    .element(page.getByRole("button", { name: /Karten kaufen/ }))
    .toBeVisible();
  await expect.element(page.getByText("2 Treffer")).toBeVisible();
  await expect
    .element(
      page.getByRole("button", {
        name: /hilfe.*Wird erst angezeigt, wenn du den Kanal öffnest\./,
      }),
    )
    .toBeVisible();
  expect(document.body.textContent).not.toMatch(/sterben|Wer stirbt/);
});

it("searches again when a message or a post of the forum changes", async () => {
  world.posts = [card("frage", 1)];
  let content = "Fünf Karten";
  world.instead = ({ path }) =>
    path === "/api/channels/hilfe/messages/search"
      ? {
          status: 200,
          body: {
            messages: world.posts.map((post) =>
              message({
                channel_id: post.id,
                author: post.author,
                content,
                created_at: post.created_at,
              }),
            ),
            has_more: false,
            matched: ["karten"],
            posts: [],
            places: { frage: { forum_id: "hilfe", title: "Wie viele?" } },
          },
        }
      : undefined;
  await world.open("hilfe");
  await openSearch();
  await page.getByRole("searchbox").fill("karten");
  await page.getByRole("button", { name: /^Bereich/ }).click();
  await page.getByRole("menuitemradio", { name: "Dieses Forum" }).click();
  const hit = (text: RegExp) => page.getByRole("button", { name: text });
  await expect.element(hit(/Fünf Karten/)).toBeVisible();

  content = "Sechs Karten";
  world.says({ op: "e", t: "e", s: "s1", c: "frage", n: 1, i: "m1" });
  await expect.element(hit(/Sechs Karten/)).toBeVisible();
  world.drop("frage");
  await expect.element(hit(/Sechs Karten/)).not.toBeInTheDocument();
});

it("follows what others do: a new post, a reply, a pin, a deletion", async () => {
  world.posts = [card("a", 2), card("b", 1)];
  await world.open("hilfe");
  await expect.poll(listed).toEqual(["a", "b"]);

  world.posts = [...world.posts, card("neu", 3)];
  world.change("neu", {});
  await expect.poll(listed).toEqual(["neu", "a", "b"]);

  const reply: Partial<PostCard> = {
    reply_count: 1,
    last_activity_at: "2026-12-10T12:00:00Z",
  };
  world.change("b", reply);
  await expect.poll(listed).toEqual(["b", "neu", "a"]);
  await expect
    .element(list.getByRole("img", { name: "1 Antwort" }))
    .toBeVisible();

  world.change("a", { pinned: true });
  await expect.poll(listed).toEqual(["a", "b", "neu"]);

  world.drop("b");
  await expect.poll(listed).toEqual(["a", "neu"]);
});

it("keeps a deleted account's post without its name and text", async () => {
  world.posts = [card("frage", 1, { reply_count: 2 })];
  await world.open("hilfe");
  const post = list.getByRole("link", { name: "frage" });
  await expect.element(post.getByText("Tom: Text von frage")).toBeVisible();
  world.says(accountDeleted("tom"));
  await expect.element(post.getByText("Gelöschtes Konto")).toBeVisible();
  await expect
    .element(post.getByText(/Text von frage/))
    .not.toBeInTheDocument();
});

it("reads the list again once the server follows the forum for it", async () => {
  world.posts = [card("a", 1)];
  await world.open("hilfe");
  await expect.poll(listed).toEqual(["a"]);
  // Published between the first read and the subscribe: no frame says so.
  world.posts = [...world.posts, card("neu", 2)];
  world.says({ op: "ok", s: "s1", c: "hilfe", n: 0, ep: "e1" });
  await expect.poll(listed).toEqual(["neu", "a"]);
});
