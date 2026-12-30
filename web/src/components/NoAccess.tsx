import { Link } from "@tanstack/react-router";

import { useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { buttonClass } from "./ui/buttonClass.ts";
import { EmptyPage } from "./ui/EmptyPage.tsx";

/** A link to a channel or conversation the viewer may not see (GEL-310):
 * said in words, without its name or an error code. */
export function NoAccess() {
  const t = useT(shell);
  const ta = useT(auth);
  return (
    <EmptyPage heading="h1" title={t("noAccess.body")}>
      <Link to="/" className={buttonClass({ variant: "primary" })}>
        {ta("notFound.home")}
      </Link>
    </EmptyPage>
  );
}
