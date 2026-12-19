// Links with their own text (`[text](url)`, GEL-333): what the reader sees
// of where they go. The desktop app's twin is
// desktop/ui/src/screens/chat/link_text.rs; both are held to
// linkText.cases.json.

import { INVISIBLE, safeHref } from "./markdown.ts";

type Link = { href: string; text: string };

/** Longer addresses are cut beside a link; its tooltip has the whole one. */
const SHOWN_MAX = 80;
const EDGES = /^[()[\]{}<>"'.,;:!?]+|[()[\]{}<>"'.,;:!?]+$/g;
/** `a.example`, `ada@a.example`, also with a port, a path or a query. */
const BARE =
  /^(?:[^\s@/?#]+@)?(?:[\p{L}\p{N}-]+\.)+\p{L}{2,}(?::\d+)?(?:[/?#].*)?$/u;

/** Whether the link's text is not simply its address. */
export function isMasked({ href, text }: Link): boolean {
  return safeHref(text) !== href;
}

/** The address to show next to a link whose text looks like another one,
 * without a name before an `@`, which is not where it leads. Null where the
 * text claims no address or the right one. */
export function realAddress(link: Link): string | null {
  if (!isMasked(link)) return null;
  const target = new URL(link.href);
  const honest = link.text.split(/\s+/).every((word) => {
    const claim = word
      .replace(INVISIBLE, "")
      .replace(EDGES, "")
      .replace(/^mailto:/i, "");
    return leadsTo(claim, target);
  });
  if (honest) return null;
  target.username = "";
  target.password = "";
  const { href } = target;
  return href.length > SHOWN_MAX ? `${href.slice(0, SHOWN_MAX)}…` : href;
}

/** Whether `claim` is no address, or one that `target` is true to: the same
 * page, or only its site. */
function leadsTo(claim: string, target: URL): boolean {
  const full = claim.includes("://");
  if (!full && !BARE.test(claim)) return true;
  if (!full && /^[^/?#]*@/.test(claim))
    return (
      target.protocol === "mailto:" &&
      target.pathname.toLowerCase() === claim.toLowerCase()
    );
  let url: URL;
  try {
    url = new URL(full ? claim : `https://${claim}`);
  } catch {
    return true;
  }
  const [site, page] = [siteOf(url), pageOf(url)];
  return page === pageOf(target) || (page === site && site === siteOf(target));
}

const siteOf = (url: URL) => url.host.replace(/^www\./, "");
const pageOf = (url: URL) =>
  (siteOf(url) + url.pathname + url.search + url.hash).replace(/\/$/, "");
