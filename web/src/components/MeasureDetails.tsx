// What a person hit by an operator measure reads under it (GEL-176): the
// reason, until when, whom to contact, and for the one the operator mailed
// how to ask for a review. The blocked server, its delisted listing and the
// refused sign-in all show it.

import { T, useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { formatDate } from "../i18n/format.ts";
import { useCurrentLocale } from "../i18n/locale.ts";
import { legalUrl } from "../public/urls.ts";
import { contactLink, type Measure } from "./measure.ts";
import "./measureDetails.css";

export function MeasureDetails({
  measure,
  review,
}: {
  measure: Measure;
  /** The review line: only for the person the measure was mailed to. */
  review: boolean;
}) {
  const t = useT(auth);
  const locale = useCurrentLocale();
  const contact = contactLink(measure.contact);
  return (
    <div className="measure-details">
      {measure.reason ? (
        <p>{t("measure.reason", { reason: measure.reason })}</p>
      ) : null}
      {measure.until ? (
        <p>
          {t("measure.until", {
            date: formatDate(measure.until, {
              dateStyle: "long",
              timeStyle: "short",
            }),
          })}
        </p>
      ) : null}
      <p>
        {contact ? (
          <T
            catalog={auth}
            k="measure.contact"
            params={{ contact: contact.label }}
            tags={{
              link: (label) =>
                contact.mail ? (
                  <a href={contact.href}>{label}</a>
                ) : (
                  <a href={contact.href} target="_blank" rel="noreferrer">
                    {label}
                  </a>
                ),
            }}
          />
        ) : (
          <T
            catalog={auth}
            k="measure.contactImprint"
            tags={{
              link: (label) => (
                <a
                  href={legalUrl(locale, "imprint")}
                  target="_blank"
                  rel="noreferrer"
                >
                  {label}
                </a>
              ),
            }}
          />
        )}
      </p>
      {review ? (
        <p className="measure-details__review">{t("measure.review")}</p>
      ) : null}
    </div>
  );
}
