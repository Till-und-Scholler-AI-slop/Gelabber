// "Seite nicht gefunden" for the places that show it: apart from the
// page itself, which brings the whole workspace along.

import { Link } from "@tanstack/react-router";

import { buttonClass } from "../components/ui/buttonClass.ts";
import { EmptyPage } from "../components/ui/EmptyPage.tsx";
import { useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";

import "./auth.css";

/** Where a page of the workspace would be. */
export function NotFound() {
  const t = useT(auth);
  return (
    <EmptyPage heading="h1" title={t("notFound.title")}>
      <Link to="/" className={buttonClass({ variant: "primary" })}>
        {t("notFound.home")}
      </Link>
    </EmptyPage>
  );
}

/** The same on the card of the sign-in pages. */
export function NotFoundCard() {
  const t = useT(auth);
  return (
    <section className="lr-auth-card">
      <h1>{t("notFound.title")}</h1>
      <div className="auth-actions">
        <Link
          to="/"
          className={buttonClass({ variant: "primary", size: "lg" })}
        >
          {t("notFound.home")}
        </Link>
      </div>
    </section>
  );
}
