// Einstellungen → Datenschutz (GEL-161): the domains whose links open
// without asking, on this device.

import { useId } from "react";

import { Button } from "../components/ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import { forgetDomain, useTrustedDomains } from "../messages/externalLinks.tsx";

export function PrivacyArea() {
  const t = useT(settings);
  const domains = useTrustedDomains((state) => state.domains);
  const headingId = useId();
  return (
    <section
      className="settings-group settings-action-section"
      aria-labelledby={headingId}
    >
      <h3 id={headingId} className="settings-group-title">
        {t("privacy.trusted.title")}
      </h3>
      <p className="settings-hint">{t("privacy.trusted.hint")}</p>
      <ul className="settings-action-list">
        {domains.length === 0 ? (
          <li className="settings-action-list__state settings-hint">
            {t("privacy.trusted.empty")}
          </li>
        ) : (
          domains.map((domain) => <DomainRow key={domain} domain={domain} />)
        )}
      </ul>
    </section>
  );
}

function DomainRow({ domain }: { domain: string }) {
  const t = useT(common);
  const id = useId();
  return (
    <li className="settings-action-row">
      <span id={id} className="settings-action-row__title">
        {domain}
      </span>
      <Button
        size="sm"
        aria-describedby={id}
        onClick={() => forgetDomain(domain)}
      >
        {t("remove")}
      </Button>
    </li>
  );
}
