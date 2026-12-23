import { describe, expect, it } from "vitest";

import {
  endOf,
  listedPosts,
  withoutPost,
  withPost,
  type LoadedPage,
} from "./pages.ts";
import type { PostCard, PostPage } from "./types.ts";

const post = (id: string, hour: number, patch: Partial<PostCard> = {}) => ({
  id,
  server_id: "s1",
  forum_id: "f1",
  title: id,
  author: { id: "tom", name: "Tom", avatar_url: null },
  created_at: `2026-12-01T${String(hour).padStart(2, "0")}:00:00Z`,
  last_activity_at: `2026-12-01T${String(hour).padStart(2, "0")}:00:00Z`,
  first_message_id: null,
  excerpt: null,
  files: 0,
  tag_ids: [],
  reply_count: 0,
  pinned: false,
  closed: false,
  following: false,
  unread_count: 0,
  ...patch,
});
const ids = (pages: PostPage[]) =>
  pages.map((page) => [
    ...page.pinned.map((row) => `!${row.id}`),
    ...page.posts.map((row) => row.id),
  ]);
const all = { sort: "activity", tags: [] } as const;
const read = (page: PostPage): LoadedPage => ({
  ...page,
  end: endOf(page.posts, "activity"),
});
const pages = (): LoadedPage[] => [
  read({
    pinned: [post("p", 1, { pinned: true })],
    posts: [post("a", 9), post("b", 7)],
    next: "1",
  }),
  read({ pinned: [], posts: [post("c", 5), post("d", 3)], next: "2" }),
];

describe("a changed post in the loaded list", () => {
  it("leaves a media channel's grid once it has no file, and comes back with one", () => {
    const gallery = { ...all, gallery: true };
    const media = [
      { id: "f", filename: "f.png", content_type: "image/png", size: 1 },
    ];
    const grid = withPost(pages(), post("b", 7, { media }), gallery);
    expect(ids(grid)).toEqual(ids(withPost(pages(), post("b", 7), all)));
    const without = withPost(grid, post("b", 7), gallery);
    expect(ids(without).flat()).not.toContain("b");
    expect(ids(withPost(without, post("b", 7, { media }), gallery))).toEqual(
      ids(grid),
    );
  });

  it("moves to its place, also across pages", () => {
    expect(ids(withPost(pages(), post("d", 8), all))).toEqual([
      ["!p", "a", "d", "b"],
      ["c"],
    ]);
    expect(ids(withPost(pages(), post("a", 4), all))).toEqual([
      ["!p", "b"],
      ["c", "a", "d"],
    ]);
  });

  it("comes with a later page when it is older than what is loaded", () => {
    expect(ids(withPost(pages(), post("a", 2), all))).toEqual([
      ["!p", "b"],
      ["c", "d"],
    ]);
    const [first, last] = pages();
    const done = [first!, { ...last!, next: undefined }];
    expect(ids(withPost(done, post("a", 2), all)).at(-1)).toEqual([
      "c",
      "d",
      "a",
    ]);
  });

  it("comes back to the end that the next page goes on after", () => {
    const up = withPost(pages(), post("d", 8), all);
    // The reply that moved it up was deleted.
    expect(ids(withPost(up, post("d", 3), all))).toEqual(ids(pages()));
  });

  it("keeps its creation's place where the newest come first", () => {
    const moved = post("d", 3, { last_activity_at: "2026-12-02T00:00:00Z" });
    expect(
      ids(withPost(pages(), moved, { ...all, sort: "newest" })).at(-1),
    ).toEqual(["c", "d"]);
  });

  it("goes to the pinned ones and comes back", () => {
    const pinned = withPost(pages(), post("b", 7, { pinned: true }), all);
    expect(ids(pinned)[0]).toEqual(["!b", "!p", "a"]);
    expect(ids(withPost(pinned, post("b", 7), all)).flat()).toEqual(
      ids(pages()).flat(),
    );
    // A pinned one that changes stays where it is.
    const again = post("p", 1, { pinned: true, title: "Neu" });
    expect(ids(withPost(pinned, again, all))).toEqual(ids(pinned));
  });

  it("leaves a list whose tags it lost", () => {
    const view = { ...all, tags: ["t1", "t2"] };
    const [first] = pages();
    const tagged = [{ ...first!, next: undefined }];
    expect(
      ids(withPost(tagged, post("a", 9, { tag_ids: ["t3"] }), view)),
    ).toEqual([["!p", "b"]]);
    expect(
      ids(withPost(tagged, post("neu", 8, { tag_ids: ["t2"] }), view)),
    ).toEqual([["!p", "a", "neu", "b"]]);
  });
});

it("a deleted post leaves every page, a doubled one shows once", () => {
  expect(ids(withoutPost(pages(), "p"))[0]).toEqual(["a", "b"]);
  const doubled = pages();
  doubled[1]!.posts.unshift(post("b", 7));
  expect(listedPosts(doubled).posts.map((row) => row.id)).toEqual([
    "a",
    "b",
    "c",
    "d",
  ]);
});
