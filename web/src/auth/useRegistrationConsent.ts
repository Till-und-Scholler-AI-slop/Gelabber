import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";

import { ApiError } from "../api/client.ts";
import { useCurrentLocale } from "../i18n/locale.ts";
import { usePublicPages } from "../public/pages.ts";
import { acceptedPages, type Consent } from "./consent.ts";
import { REGISTRATION_QUERY_KEY, useMinAge } from "./registration.ts";

/** The consent of a form that creates an account, and its box's state. */
export function useRegistrationConsent() {
  const pages = acceptedPages(usePublicPages().legal, useCurrentLocale());
  const minAge = useMinAge();
  const [ageConfirmed, setAgeConfirmed] = useState(false);
  const client = useQueryClient();
  const consent: Consent = { pages, minAge, ageConfirmed };
  return {
    consent,
    setAgeConfirmed,
    /** A refusal that asks for the age while no box shows: the minimum
     * age was set after the page loaded, so ask the instance again. */
    refused: (error: unknown) => {
      if (
        minAge === null &&
        error instanceof ApiError &&
        "age_confirmed" in error.fields
      )
        void client.invalidateQueries({ queryKey: REGISTRATION_QUERY_KEY });
    },
  };
}
