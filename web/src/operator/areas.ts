// The pages of the operator area, by their URL slug: `/operator/<page>`.
// The order is the sidebar's.

export const OPERATOR_PAGES = [
  "invites",
  "accounts",
  "servers",
  "reports",
  "feedback",
  "usage",
  "notice",
] as const;

export type OperatorPage = (typeof OPERATOR_PAGES)[number];

/** Where `/operator` and the user menu's "Betrieb" lead. */
export const DEFAULT_OPERATOR_PAGE: OperatorPage = "servers";

/**
 * The area lived at `/betrieb/<page>` with German slugs until GEL-257.
 * Operator mails already sent link there, so these forward for good.
 */
const OLD_OPERATOR_PAGES: ReadonlyMap<string, OperatorPage> = new Map([
  ["einladungen", "invites"],
  ["konten", "accounts"],
  ["server", "servers"],
  ["meldungen", "reports"],
  ["feedback", "feedback"],
  ["auslastung", "usage"],
]);

/** The page an old `/betrieb/<page>` slug now is, if it is one. */
export function oldOperatorPage(slug: string): OperatorPage | undefined {
  return OLD_OPERATOR_PAGES.get(slug);
}

export function isOperatorPage(value: unknown): value is OperatorPage {
  return (OPERATOR_PAGES as readonly unknown[]).includes(value);
}

/**
 * `?q=`: what a page's search starts with ("In Serverliste zeigen" from
 * Meldungen). `?entry=`: the feedback entry an operator mail links to.
 * `?server=`: Meldungen shows only that server's reports.
 */
export type OperatorSearch = { q?: string; entry?: string; server?: string };

/** The API takes searches of up to 100 characters. */
export const SEARCH_MAX = 100;

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

export function validateOperatorSearch(
  search: Record<string, unknown>,
): OperatorSearch {
  const q = typeof search.q === "string" ? search.q.trim() : "";
  const entry = uuidOf(search.entry);
  const server = uuidOf(search.server);
  return {
    ...(q ? { q: q.slice(0, SEARCH_MAX) } : {}),
    ...(entry ? { entry } : {}),
    ...(server ? { server } : {}),
  };
}

const uuidOf = (value: unknown): string =>
  typeof value === "string" && UUID.test(value) ? value.toLowerCase() : "";
