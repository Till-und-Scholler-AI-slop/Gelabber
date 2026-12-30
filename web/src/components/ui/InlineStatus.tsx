import { CheckIcon, WarningIcon } from "../Icons.tsx";
import type { InlineStatusValue } from "./useInlineStatus.ts";
import "./ui.css";

/**
 * A status line that is always mounted, so screen readers announce what is
 * written into it ("Gespeichert.", "Link kopiert"). Empty, it takes no room.
 * A line with an `action` ends in its button ("Rückgängig").
 */
export function InlineStatus({
  id,
  status,
  className,
}: {
  id?: string;
  status: InlineStatusValue;
  className?: string;
}) {
  return (
    <span
      id={id}
      role="status"
      className={[
        "ui-inline-status",
        status ? `ui-inline-status--${status.tone}` : undefined,
        className,
      ]
        .filter(Boolean)
        .join(" ")}
    >
      {status?.tone === "success" ? <CheckIcon size={14} /> : null}
      {status?.tone === "error" ? <WarningIcon size={14} /> : null}
      {status?.message}
      {status?.action ? (
        <button
          type="button"
          className="ui-inline-status__action"
          onClick={status.action.onClick}
        >
          {status.action.label}
        </button>
      ) : null}
    </span>
  );
}
