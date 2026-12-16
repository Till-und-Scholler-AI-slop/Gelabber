// The frame of every operator page: the shell's empty header line, then a
// title and a one-line description above the page's content, and the
// configuration warnings of the API while there are any (GEL-172).

import type { ReactNode } from "react";

import { WarningIcon } from "../components/Icons.tsx";
import { useT } from "../i18n/catalog.ts";
import { operator } from "../i18n/catalogs/operator.ts";
import { REPOSITORY_URL } from "../pages/about.ts";
import type { OperatorPage } from "./areas.ts";
import { useOperatorOverview } from "./queries.ts";
import type { StartupWarning } from "./types.ts";
import "./operator.css";

export function OperatorPageFrame({
  page,
  children,
}: {
  page: OperatorPage;
  children?: ReactNode;
}) {
  const t = useT(operator);
  const warnings = useOperatorOverview().data?.warnings ?? [];
  return (
    <div className="operator-screen">
      {/* The shell's header line, empty here as in the reference. Not a
          conversation header, so a phone keeps its top bar in the flow. */}
      <div className="operator-header" aria-hidden="true" />
      <div className="operator-scroll">
        <section className="operator-page" aria-labelledby="operator-title">
          <header className="operator-page-head">
            <h1 id="operator-title">{t(`page.${page}.title`)}</h1>
            <p>{t(`page.${page}.description`)}</p>
          </header>
          {warnings.length > 0 ? <Warnings warnings={warnings} /> : null}
          {children}
        </section>
      </div>
    </div>
  );
}

/** Each line as the API logged it, and where the docs say what to do. */
function Warnings({ warnings }: { warnings: StartupWarning[] }) {
  const t = useT(operator);
  return (
    <section
      className="operator-warnings"
      aria-labelledby="operator-warnings-title"
    >
      <h2 id="operator-warnings-title">
        <WarningIcon size={16} />
        {t("warnings.title")}
      </h2>
      <ul>
        {warnings.map((warning) => (
          <li key={`${warning.docs}\n${warning.text}`}>
            <p>{warning.text}</p>
            <a
              href={`${REPOSITORY_URL}/blob/main/${warning.docs}`}
              target="_blank"
              rel="noopener noreferrer"
            >
              {t("warnings.docs")}
            </a>
          </li>
        ))}
      </ul>
    </section>
  );
}
