import type { ReactNode } from "react";

import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import type { SettingsSection } from "../pages/settingsAreas.ts";
import { useSettingsSection } from "../pages/settingsSection.ts";
import type { SettingsScope } from "./settingsScope.ts";
import { Badge } from "./ui/Badge.tsx";

/**
 * A titled group of settings. The tag says where they are kept: on this
 * device only, or with the account on every device. A quiet tag: the
 * accent is for the page's actions. A group with an `id` is a link's
 * target, and takes the focus when the link leads there.
 */
export function SettingsGroup({
  id,
  section,
  title,
  scope,
  children,
}: {
  id?: string;
  /** The title is this section's heading, which an address can open. */
  section?: SettingsSection;
  title: ReactNode;
  scope?: SettingsScope;
  children: ReactNode;
}) {
  const heading = (
    <>
      <span>{title}</span>
      {scope ? <ScopeTag scope={scope} /> : null}
    </>
  );
  return (
    <fieldset id={id} tabIndex={id ? -1 : undefined} className="settings-group">
      {section ? (
        <SectionLegend section={section}>{heading}</SectionLegend>
      ) : (
        <legend className="settings-group-legend">{heading}</legend>
      )}
      {children}
    </fieldset>
  );
}

function SectionLegend({
  section,
  children,
}: {
  section: SettingsSection;
  children: ReactNode;
}) {
  return (
    <legend
      {...useSettingsSection<HTMLLegendElement>(section)}
      className="settings-group-legend"
    >
      {children}
    </legend>
  );
}

export function ScopeTag({ scope }: { scope: SettingsScope }) {
  const t = useT(common);
  return <Badge>{t(`scope.${scope}`)}</Badge>;
}
