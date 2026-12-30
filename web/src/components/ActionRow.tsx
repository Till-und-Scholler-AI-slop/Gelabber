import { useId, type ReactNode } from "react";

import "./settingsRows.css";
import { InlineStatus } from "./ui/InlineStatus.tsx";
import type { InlineStatusValue } from "./ui/useInlineStatus.ts";

/** A setting in a list (SettingsRows.tsx): the name and its hint on the
 * left, the row's button on the right. */
export function ActionRow({
  setting,
  title,
  badge,
  hint,
  status = null,
  action,
  children,
}: {
  /** What an address names (pages/settingsSearch.ts). */
  setting?: string;
  title: string;
  /** A tag after the title, such as "Neu". */
  badge?: ReactNode;
  hint?: ReactNode;
  status?: InlineStatusValue;
  action?: (describedBy: string) => ReactNode;
  children?: ReactNode;
}) {
  const id = useId();
  return (
    <li className="setting-row" data-setting={setting}>
      <div className="setting-row__text">
        <span id={`${id}-title`} className="setting-row__title">
          {title}
          {badge}
        </span>
        {hint ? (
          <span id={`${id}-hint`} className="setting-hint">
            {hint}
          </span>
        ) : null}
        <InlineStatus status={status} />
      </div>
      {action ? (
        <div className="setting-row__control">
          {action(hint ? `${id}-title ${id}-hint` : `${id}-title`)}
        </div>
      ) : null}
      {children}
    </li>
  );
}
