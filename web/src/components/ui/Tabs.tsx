import type { ReactNode } from "react";

import { nextChipIndex } from "./chipKeys.ts";

/** A row of tabs; its panel is `role="tabpanel"` with the id `<id>-panel`. */
export function Tabs<T extends string>({
  id,
  label,
  tabs,
  value,
  onChange,
}: {
  /** From `useId`, shared with the panel. */
  id: string;
  label: string;
  tabs: readonly { id: T; label: ReactNode }[];
  value: T;
  onChange: (tab: T) => void;
}) {
  return (
    <div role="tablist" aria-label={label} className="ui-tabs">
      {tabs.map((tab, index) => (
        <button
          key={tab.id}
          type="button"
          role="tab"
          id={`${id}-${tab.id}`}
          aria-controls={`${id}-panel`}
          aria-selected={value === tab.id}
          tabIndex={value === tab.id ? 0 : -1}
          className="ui-tab"
          onClick={() => onChange(tab.id)}
          onKeyDown={(event) => {
            const next = nextChipIndex(
              event.key,
              index,
              tabs.map(() => false),
            );
            if (next === null) return;
            event.preventDefault();
            onChange(tabs[next]!.id);
            const sibling = event.currentTarget.parentElement?.children[next];
            if (sibling instanceof HTMLElement) sibling.focus();
          }}
        >
          {tab.label}
        </button>
      ))}
    </div>
  );
}
