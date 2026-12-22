import { useId, type ReactNode } from "react";

import type { SettingsSection } from "../pages/settingsAreas.ts";
import { useSettingsSection } from "../pages/settingsSection.ts";
import { InlineStatus } from "./ui/InlineStatus.tsx";
import type { InlineStatusValue } from "./ui/useInlineStatus.ts";

/** Title and hint on the left, the row's button on the right. */
export function ActionRow({
  section,
  title,
  badge,
  hint,
  status,
  action,
  children,
}: {
  /** The title is this section's heading, which an address can open. */
  section?: SettingsSection;
  title: string;
  /** A tag after the title, such as "Dieses Gerät". */
  badge?: ReactNode;
  hint: string;
  status: InlineStatusValue;
  action: (describedBy: string) => ReactNode;
  children?: ReactNode;
}) {
  const id = useId();
  const titleId = section ?? `${id}-title`;
  const heading = (
    <>
      {title}
      {badge}
    </>
  );
  return (
    <li className="settings-action-row">
      <div className="settings-action-row__text">
        {section ? (
          <SectionTitle section={section}>{heading}</SectionTitle>
        ) : (
          <span id={titleId} className="settings-action-row__title">
            {heading}
          </span>
        )}
        <span id={`${id}-hint`} className="settings-hint">
          {hint}
        </span>
        <InlineStatus status={status} />
      </div>
      {action(`${titleId} ${id}-hint`)}
      {children}
    </li>
  );
}

function SectionTitle({
  section,
  children,
}: {
  section: SettingsSection;
  children: ReactNode;
}) {
  return (
    <h4
      {...useSettingsSection<HTMLHeadingElement>(section)}
      className="settings-action-row__title"
    >
      {children}
    </h4>
  );
}
