import { Link, useRouter } from "@tanstack/react-router";
import { useState } from "react";

import { useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";

import "./auth.css";

/** Any path the app does not know, as a whole page (no layout around it). */
export function NotFoundPage() {
  return (
    <main className="mx-auto max-w-3xl px-6 py-10">
      <NotFoundCard />
    </main>
  );
}

/** The same notice inside a layout whose `<Outlet />` already sits in a
 * `<main>`. "Zurück" only when this tab has a page to go back to: one
 * opened from a link elsewhere has none. */
export function NotFoundCard() {
  const t = useT(auth);
  const { history } = useRouter();
  const [canGoBack] = useState(() => history.length > 1);
  return (
    <section className="lr-auth-card mx-auto w-full max-w-sm">
      <h1>{t("notFound.title")}</h1>
      <p className="auth-lead">{t("notFound.body")}</p>
      <p className="auth-footer auth-footer--actions">
        {canGoBack ? (
          <button
            type="button"
            className="auth-link"
            onClick={() => history.back()}
          >
            {t("notFound.back")}
          </button>
        ) : null}
        <Link to="/" className="auth-link">
          {t("notFound.home")}
        </Link>
      </p>
    </section>
  );
}
