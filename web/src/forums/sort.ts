import { create } from "zustand";

import { readStored, writeStored } from "../lib/storage.ts";
import type { PostSort } from "./types.ts";

const KEY = "gelabber.forum.sort";

/** How this device sorts the posts of every forum. */
export const usePostSort = create<PostSort>(() =>
  readStored(KEY) === "newest" ? "newest" : "activity",
);

export function rememberPostSort(sort: PostSort): void {
  usePostSort.setState(sort, true);
  writeStored(KEY, sort);
}

const NO_TAGS: readonly string[] = [];

/** The tags each forum is filtered by, by its id, until the page is left. */
export const usePostFilters = create<Record<string, readonly string[]>>(
  () => ({}),
);

export const usePostFilter = (forumId: string) =>
  usePostFilters((filters) => filters[forumId] ?? NO_TAGS);

export const choosePostTags = (forumId: string, tagIds: readonly string[]) =>
  usePostFilters.setState({ [forumId]: tagIds });

/** How far each forum's list is scrolled, by the forum's id: "Zurück" from a
 * post leads to where it was opened. */
export const listPlaces = new Map<string, number>();
