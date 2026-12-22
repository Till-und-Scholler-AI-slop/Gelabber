// `/discover?q=…&lang=…&topic=…`: the search and the two filters live in the
// address, so a reload or a shared link keeps them.

import { QUERY_MAX } from "./rules.ts";
import { isTopic, type Topic } from "./topics.ts";

export type DiscoverSearch = { q?: string; lang?: string; topic?: Topic };

const LANGUAGE = /^[a-z]{2}$/;

export function validateDiscoverSearch(
  search: Record<string, unknown>,
): DiscoverSearch {
  const out: DiscoverSearch = {};
  // The router reads an all-digit search as a number.
  const raw = typeof search.q === "number" ? String(search.q) : search.q;
  const q = typeof raw === "string" ? raw.trim() : "";
  if (q) out.q = Array.from(q).slice(0, QUERY_MAX).join("");
  if (typeof search.lang === "string" && LANGUAGE.test(search.lang))
    out.lang = search.lang;
  if (isTopic(search.topic)) out.topic = search.topic;
  return out;
}
