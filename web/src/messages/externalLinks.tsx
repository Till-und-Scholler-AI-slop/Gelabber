// Links to other sites ask before they open (GEL-161), unless their domain
// is trusted on this device. The desktop app follows the same rule and
// keeps its own list.

import type { MouseEvent } from "react";
import { create } from "zustand";

import { confirmAction } from "../components/confirm.ts";
import { isPlainClick } from "../components/plainClick.ts";
import { Checkbox } from "../components/ui/Checkbox.tsx";
import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { ownOrigin, parseAppLink } from "./appLinks.ts";
import { LinkAddress } from "./LinkAddress.tsx";

const STORAGE_KEY = "gelabber.trustedDomains";

/** The key a domain is trusted under: the host name (the parser lower-cases
 * it) without one leading `www.` that has more after it. Null for anything
 * but an http(s) URL. */
export function trustedDomain(href: string): string | null {
  let url: URL;
  try {
    url = new URL(href);
  } catch {
    return null;
  }
  if (url.protocol !== "http:" && url.protocol !== "https:") return null;
  return url.hostname.replace(/^www\.(?=.)/, "");
}

/** Sorted, without duplicates; anything else in storage reads as empty. */
export function parseTrustedDomains(saved: unknown): string[] {
  if (!Array.isArray(saved)) return [];
  const domains = saved.filter((item) => typeof item === "string");
  return [...new Set(domains)].sort();
}

function load(): string[] {
  try {
    return parseTrustedDomains(
      JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "null"),
    );
  } catch {
    return [];
  }
}

function save(domains: string[]) {
  useTrustedDomains.setState({ domains });
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(domains));
  } catch {
    /* Trusted for this session only when storage is disabled. */
  }
}

export const useTrustedDomains = create<{ domains: string[] }>(() => ({
  domains: load(),
}));

export function trustDomain(domain: string) {
  save(parseTrustedDomains([...useTrustedDomains.getState().domains, domain]));
}

export function forgetDomain(domain: string) {
  save(useTrustedDomains.getState().domains.filter((d) => d !== domain));
}

/** The domain to ask about, or null when the link opens without asking:
 * not http(s), on this instance, or a trusted domain. */
function domainToAsk(href: string): string | null {
  const domain = trustedDomain(href);
  if (domain === null || new URL(href).origin === ownOrigin()) return null;
  return useTrustedDomains.getState().domains.includes(domain) ? null : domain;
}

/** Click handler for a link that opens in a new tab. A plain click or the
 * keyboard asks first; a middle or modified click stays the browser's. */
export function confirmLeaving(event: MouseEvent<HTMLAnchorElement>) {
  if (!isPlainClick(event)) return;
  const href = event.currentTarget.href;
  const domain = domainToAsk(href);
  if (domain === null) return;
  event.preventDefault();
  void askAndOpen(href, domain);
}

/** Opens a message's link as a tap on it does (GEL-343). `openInApp` goes to
 * a page of this app, or says false where it cannot. */
export function openLink(href: string, openInApp: (path: string) => boolean) {
  const origin = ownOrigin();
  const inApp = origin && parseAppLink(href, origin);
  if (inApp && openInApp(inApp.path)) return;
  const domain = domainToAsk(href);
  if (domain !== null) void askAndOpen(href, domain);
  else if (/^https?:/i.test(href))
    window.open(href, "_blank", "noopener,noreferrer");
  else window.open(href, "_self");
}

async function askAndOpen(href: string, domain: string) {
  let trust = false;
  const confirmed = await confirmAction({
    title: translate(chat, "leave.title"),
    message: translate(chat, "leave.message"),
    details: (
      <>
        <LinkAddress href={href} />
        <Checkbox
          label={translate(chat, "leave.trust", { domain })}
          onChange={(event) => {
            trust = event.target.checked;
          }}
        />
      </>
    ),
    confirmLabel: translate(chat, "leave.open"),
    tone: "neutral",
  });
  if (!confirmed) return;
  if (trust) trustDomain(domain);
  window.open(href, "_blank", "noopener,noreferrer");
}
