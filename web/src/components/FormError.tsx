import { useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { copyText } from "../servers/clipboard.ts";
import { CopyButton } from "./ui/CopyButton.tsx";
import "./ui/ui.css";

/**
 * Form-level error (wrong password, server unreachable, …): the one alert a
 * failed submit announces. Field errors are shown at their fields, quietly.
 * A server fault's `reference`, which the message names, can be copied.
 */
export function FormError({
  message,
  reference,
}: {
  message: string | null;
  reference?: string | null;
}) {
  const t = useT(auth);
  if (!message) return null;
  if (!reference)
    return (
      <p role="alert" className="ui-form-error">
        {message}
      </p>
    );
  // The button stays out of the alert, which reads only the message.
  return (
    <div className="ui-form-error">
      <p role="alert">{message}</p>
      <CopyButton
        size="sm"
        variant="ghost"
        iconSize={14}
        className="ui-form-error__copy"
        onCopy={() => copyText(reference)}
      >
        {t("error.copyReference")}
      </CopyButton>
    </div>
  );
}
