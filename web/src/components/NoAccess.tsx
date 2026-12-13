import { Link } from "@tanstack/react-router";

import { useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { shell } from "../i18n/catalogs/shell.ts";

import "../pages/auth.css";

/** A link to a channel or conversation the viewer may not see (GEL-310):
 * said in words, without its name or an error code. */
export function NoAccess() {
  const t = useT(shell);
  const ta = useT(auth);
  return (
    <div className="px-6 py-10">
      <section className="lr-auth-card mx-auto w-full max-w-sm">
        <h1>{t("noAccess.title")}</h1>
        <p className="auth-lead">{t("noAccess.body")}</p>
        <p className="auth-footer auth-footer--actions">
          <Link to="/" className="auth-link">
            {ta("notFound.home")}
          </Link>
        </p>
      </section>
    </div>
  );
}
