// How a search compares names, in every list that finds people or roles by
// name: "jose" finds "José" (GEL-961).

/** A text as a search compares it: lower case, without accents. */
export function folded(text: string): string {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
}

/** Whether a search finds the name: the query, trimmed, anywhere in it,
 * ignoring case and accents. An empty query finds everything. */
export function matchesQuery(name: string, query: string): boolean {
  return folded(name).includes(folded(query.trim()));
}
