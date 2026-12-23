// The diagnostics at the end of Settings → Audio (#570). The call bar's
// connection popover and "Alle Details" link here with the section's hash.

import { useT } from "../i18n/catalog.ts";
import { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";
import { useSettingsSection } from "../pages/settingsSection.ts";
import { DIAGNOSTICS_SECTION } from "./mediaSettingsLink.ts";
import { VoiceDiagnostics } from "./VoiceDiagnostics.tsx";

export function DiagnosticsSection() {
  const t = useT(voiceSettings);
  const heading = useSettingsSection<HTMLHeadingElement>(DIAGNOSTICS_SECTION);
  return (
    <section
      className="media-group settings-diagnostics"
      aria-labelledby={DIAGNOSTICS_SECTION}
    >
      <header className="media-group-head">
        <h3 {...heading}>{t("diagnostics.title")}</h3>
      </header>
      <VoiceDiagnostics />
    </section>
  );
}
