import type { Consent } from "../auth/consent.ts";
import { acceptanceKey } from "../auth/consent.ts";
import { T, useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { Checkbox } from "./ui/Checkbox.tsx";

/**
 * The end of a form that creates an account (GEL-251): the box "I am at
 * least {age} years old" while the instance has a minimum age, then what
 * creating the account accepts while terms or a privacy policy are
 * published. The links open a new tab, so the form keeps what was typed.
 */
export function RegistrationConsent({
  consent,
  onAgeConfirmed,
  error,
}: {
  consent: Consent;
  onAgeConfirmed: (confirmed: boolean) => void;
  error: string | undefined;
}) {
  const t = useT(auth);
  const { pages, minAge } = consent;
  const link = (href: string | undefined) => (text: string) => (
    <a
      href={href}
      target="_blank"
      rel="noopener noreferrer"
      className="auth-link"
    >
      {text}
    </a>
  );
  return (
    <>
      {minAge !== null ? (
        <div className="ui-form-field">
          <Checkbox
            id="age_confirmed"
            label={t("consent.age", { age: minAge })}
            checked={consent.ageConfirmed}
            onChange={(event) => onAgeConfirmed(event.target.checked)}
            aria-invalid={error ? true : undefined}
            aria-describedby={error ? "age_confirmed-error" : undefined}
          />
          {error ? (
            <p id="age_confirmed-error" className="ui-field-error">
              {error}
            </p>
          ) : null}
        </div>
      ) : null}
      {pages ? (
        <p className="auth-quiet">
          <T
            catalog={auth}
            k={acceptanceKey(pages)}
            tags={{ terms: link(pages.terms), privacy: link(pages.privacy) }}
          />
        </p>
      ) : null}
    </>
  );
}
