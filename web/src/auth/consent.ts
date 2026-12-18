// What a new account accepts (GEL-251): the published terms and privacy
// policy, and the instance's minimum age. "Konto anlegen" and the name step
// of a provider sign-in both ask, and the API stores when it was given.

import type { FieldCode } from "../api/client.ts";
import type { Locale } from "../i18n/locale.ts";
import { legalPageUrl, type PublicPages } from "../public/pages.ts";

/** The pages the line links, each in the UI language where there is one. */
export type AcceptedPages =
  | { terms: string; privacy: string }
  | { terms: string; privacy?: undefined }
  | { terms?: undefined; privacy: string };

/** The published terms and privacy policy; `null` when neither is, and
 * the form then says nothing about them. */
export function acceptedPages(
  legal: PublicPages["legal"],
  locale: Locale,
): AcceptedPages | null {
  const terms = legal.terms && legalPageUrl(legal.terms, locale);
  const privacy = legal.privacy && legalPageUrl(legal.privacy, locale);
  if (terms && privacy) return { terms, privacy };
  if (terms) return { terms };
  if (privacy) return { privacy };
  return null;
}

/** The catalog line for what is published. */
export function acceptanceKey(
  pages: AcceptedPages,
): "consent.termsAndPrivacy" | "consent.terms" | "consent.privacy" {
  if (pages.terms && pages.privacy) return "consent.termsAndPrivacy";
  return pages.terms ? "consent.terms" : "consent.privacy";
}

/** What a registration sends: the line was shown, the box was ticked. */
export type ConsentBody = { accept_terms: boolean; age_confirmed: boolean };

export type Consent = {
  pages: AcceptedPages | null;
  /** `API_MIN_AGE`; `null`: no box. */
  minAge: number | null;
  ageConfirmed: boolean;
};

export function consentBody(consent: Consent): ConsentBody {
  return {
    accept_terms: consent.pages !== null,
    age_confirmed: consent.minAge !== null && consent.ageConfirmed,
  };
}

/** The client-side check of the box, as the API's `age_confirmed`. */
export function validateAge(consent: Consent): FieldCode | null {
  return consent.minAge !== null && !consent.ageConfirmed ? "required" : null;
}
