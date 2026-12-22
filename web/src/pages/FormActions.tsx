import { useId } from "react";

import { SubmitButton } from "../components/SubmitButton.tsx";
import { Button } from "../components/ui/Button.tsx";
import { InlineStatus } from "../components/ui/InlineStatus.tsx";
import type { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { useUnsavedForm } from "./unsavedForms.ts";

/**
 * The row under a server settings form: "Speichern", "Zurücksetzen" while
 * something is changed, and how the save went. While `dirty`, leaving the
 * settings asks first.
 */
export function FormActions({
  dirty,
  pending,
  status,
  onReset,
}: {
  dirty: boolean;
  pending: boolean;
  status: ReturnType<typeof useInlineStatus>["status"];
  /** Back to the saved values, without a question. */
  onReset: () => void;
}) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const unchangedId = useId();
  useUnsavedForm(dirty);
  // As on Profil: why Speichern waits, next to it.
  const unchanged = !dirty && !pending && !status;
  return (
    <div className="settings-actions">
      <SubmitButton
        pending={pending}
        pendingLabel={t("general.saving")}
        disabled={!dirty}
        aria-describedby={unchanged ? unchangedId : undefined}
      >
        {tc("save")}
      </SubmitButton>
      {dirty ? (
        <Button
          variant="ghost"
          disabled={pending}
          onClick={(event) => {
            onReset();
            // The button goes; the section's heading keeps the place.
            event.currentTarget
              .closest("section")
              ?.querySelector("h2")
              ?.focus({ preventScroll: true });
          }}
        >
          {t("general.reset")}
        </Button>
      ) : null}
      {unchanged ? (
        <span id={unchangedId} className="settings-hint">
          {t("general.unchanged")}
        </span>
      ) : null}
      <InlineStatus status={status} />
    </div>
  );
}
