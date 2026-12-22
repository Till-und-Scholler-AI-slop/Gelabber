// `/discover?q=…&lang=…&topic=…`: the search and the two filters live in the
// address, so a reload or a shared link keeps them.

import { QUERY_MAX } from "./rules.ts";
import { isTopic, type Topic } from "./topics.ts";

export type DiscoverSearch = { q?: string; lang?: string; topic?: Topic };

const LANGUAGE = /^[a-z]{2}$/;

/** Names every key: the router lays this over the raw address, where a value
 * that was only left out would stay. */
export function validateDiscoverSearch(
  search: Record<string, unknown>,
): DiscoverSearch {
  // The router reads an all-digit search as a number.
  const raw = typeof search.q === "number" ? String(search.q) : search.q;
  const q = typeof raw === "string" ? raw.trim() : "";
  const { lang, topic } = search;
  return {
    q: Array.from(q).slice(0, QUERY_MAX).join("") || undefined,
    lang: typeof lang === "string" && LANGUAGE.test(lang) ? lang : undefined,
    topic: isTopic(topic) ? topic : undefined,
  };
}
