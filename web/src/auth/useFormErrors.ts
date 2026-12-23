import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type RefObject,
} from "react";

import { ApiError } from "../api/client.ts";
import { translate } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import {
  apiErrorMessage,
  errorMessage,
  fieldMessages,
  shownReference,
} from "./rules.ts";
import { useCooldown } from "./useCooldown.ts";

export type FormErrors = {
  form: string | null;
  fields: Record<string, string>;
  /** The reference `form` names, for its copy button (GEL-216). */
  reference: string | null;
};

const EMPTY: FormErrors = { form: null, fields: {}, reference: null };

/**
 * The one announced line for a set of field errors. A single error needs
 * none: focus moves to its field, which reads it out. Several get a summary,
 * so a screen reader hears one alert instead of one per field.
 */
export function fieldSummary(fields: Record<string, string>): string | null {
  return Object.keys(fields).length > 1
    ? translate(auth, "error.validationFailed")
    : null;
}

/** Moves focus to the first invalid control, in document order. False while
 *  there is none, or while it takes no focus because it is still disabled. */
function focusFirstInvalid(root: ParentNode | null | undefined): boolean {
  const field = root?.querySelector<HTMLElement>('[aria-invalid="true"]');
  field?.focus();
  return field != null && document.activeElement === field;
}

/** How long to wait, from two minutes on in minutes: five wrong two-factor
 * codes block for a quarter of an hour (GEL-258). */
function waitMessage(seconds: number): string {
  return seconds < 120
    ? translate(auth, "form.rateLimited", { count: seconds })
    : translate(auth, "form.rateLimitedMinutes", {
        count: Math.ceil(seconds / 60),
      });
}

/**
 * Inline error state for a form: per-field messages plus one form-level
 * message. `fromError` maps an `ApiError` (or anything thrown) onto it.
 * With `form`, focus moves to the first invalid field once it is marked and
 * enabled, however many renders that takes (GEL-745).
 * The limit on username changes is an error of that field.
 * A rate limit with a known wait starts `cooldown`, the seconds until the
 * form may be sent again.
 */
export function useFormErrors(form?: RefObject<HTMLFormElement | null>) {
  const [errors, setErrors] = useState<FormErrors>(EMPTY);
  const { seconds: cooldown, start: startCooldown } = useCooldown();

  const focusDue = useRef(false);
  useEffect(() => {
    if (focusDue.current && focusFirstInvalid(form?.current)) {
      focusDue.current = false;
    }
  });
  const show = useCallback((next: FormErrors) => {
    focusDue.current = Object.keys(next.fields).length > 0;
    setErrors(next);
  }, []);

  const clear = useCallback(() => show(EMPTY), [show]);

  const clearField = useCallback((field: string) => {
    focusDue.current = false;
    setErrors((current) => {
      if (!(field in current.fields) && current.form === null) return current;
      const fields = { ...current.fields };
      delete fields[field];
      return { form: null, fields, reference: null };
    });
  }, []);

  const setFields = useCallback(
    (fields: Record<string, string>) =>
      show({ form: fieldSummary(fields), fields, reference: null }),
    [show],
  );

  const fromError = useCallback(
    (error: unknown) => {
      if (error instanceof ApiError) {
        if (error.code === "rate_limited" && error.retryAfter) {
          const seconds = Math.ceil(error.retryAfter);
          startCooldown(seconds);
          show({ form: waitMessage(seconds), fields: {}, reference: null });
          return;
        }
        const fields =
          error.code === "username_change_limit"
            ? { username: apiErrorMessage(error) }
            : fieldMessages(error.fields);
        const hasFieldErrors = Object.keys(fields).length > 0;
        show({
          form: hasFieldErrors ? fieldSummary(fields) : apiErrorMessage(error),
          fields,
          reference: hasFieldErrors ? null : shownReference(error),
        });
        return;
      }
      if (error instanceof DOMException && error.name === "AbortError") {
        return;
      }
      show({ form: errorMessage("internal"), fields: {}, reference: null });
    },
    [show, startCooldown],
  );

  /** A form-level message of the form's own, such as a closed passkey
   * prompt (GEL-262). */
  const setForm = useCallback(
    (message: string) => show({ form: message, fields: {}, reference: null }),
    [show],
  );

  return { errors, clear, clearField, setFields, setForm, fromError, cooldown };
}
