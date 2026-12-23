import { create } from "zustand";

import type { PostSort } from "./types.ts";

const KEY = "gelabber.forum.sort";

function load(): PostSort {
  try {
    return localStorage.getItem(KEY) === "newest" ? "newest" : "activity";
  } catch {
    return "activity";
  }
}

/** How this device sorts the posts of every forum. */
export const usePostSort = create<PostSort>(() => load());

export function rememberPostSort(sort: PostSort): void {
  usePostSort.setState(sort, true);
  try {
    localStorage.setItem(KEY, sort);
  } catch {
    /* Storage can be blocked; the choice still holds for this tab. */
  }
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
