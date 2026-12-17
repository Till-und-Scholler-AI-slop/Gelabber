// The crossed bell at the end of a channel or conversation row that is
// muted, or set to "Nichts" on its own (GEL-195).
import { useId, type FocusEvent, type ReactNode } from "react";

import { BellOffIcon } from "./Icons.tsx";
import { useTooltip } from "./ui/Tooltip.tsx";

/**
 * `text` (null: no bell) in a tooltip on the bell, and on the row link's
 * keyboard focus, where the bell is no Tab stop of its own. The link
 * spreads `focus` and adds `describedBy` to its description: a screen
 * reader hears the text there.
 */
export function useRowBell(text: string | null): {
  icon: ReactNode;
  describedBy: string | undefined;
  focus: {
    onFocus?: (event: FocusEvent<HTMLElement>) => void;
    onBlur?: () => void;
  };
} {
  const id = useId();
  const { trigger, tooltip } = useTooltip({ label: text ?? "" });
  if (!text) return { icon: null, describedBy: undefined, focus: {} };
  return {
    icon: (
      <span
        className="row-bell"
        onPointerEnter={trigger.onPointerEnter}
        onPointerLeave={trigger.onPointerLeave}
      >
        <BellOffIcon size={14} />
        <span id={id} hidden>
          {text}
        </span>
        {tooltip}
      </span>
    ),
    describedBy: id,
    focus: { onFocus: trigger.onFocus, onBlur: trigger.onBlur },
  };
}
