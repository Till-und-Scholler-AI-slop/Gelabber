import type { ReactNode } from "react";

import "./ui.css";

/**
 * Label, control and one line under it: the error when there is one,
 * otherwise the hint. The control takes `id` and `fieldDescription(id, …)`.
 * The error is not a live region: the form's `FormError` is the one summary
 * that is announced.
 */
export function FormField({
  id,
  label,
  hint,
  error,
  children,
}: {
  id: string;
  /** `null` where the control names itself. */
  label: ReactNode;
  hint?: ReactNode;
  error?: string | null | undefined;
  children: ReactNode;
}) {
  return (
    <div className="ui-form-field">
      {label === null ? null : (
        <label htmlFor={id} className="ui-label">
          {label}
        </label>
      )}
      {children}
      {error ? (
        <p id={`${id}-error`} className="ui-field-error">
          {error}
        </p>
      ) : hint ? (
        <p id={`${id}-hint`} className="ui-hint">
          {hint}
        </p>
      ) : null}
    </div>
  );
}
