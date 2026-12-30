import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import "./settingsRows.css";
import { SubmitButton } from "./SubmitButton.tsx";
import { Button } from "./ui/Button.tsx";
import { InlineStatus } from "./ui/InlineStatus.tsx";
import type { InlineStatusValue } from "./ui/useInlineStatus.ts";

/**
 * The one bar that saves a page of the settings, personal and of a server:
 * at the bottom of the page while something is changed, and for a moment
 * after, to say how it went. The last element of the page's form.
 */
export function SaveBar({
  dirty,
  pending,
  disabled = false,
  status,
  onDiscard,
}: {
  dirty: boolean;
  pending: boolean;
  /** Something else has to end first. */
  disabled?: boolean;
  status: InlineStatusValue;
  /** Back to the saved values, without a question. */
  onDiscard: () => void;
}) {
  const t = useT(settings);
  const tc = useT(common);
  const open = dirty || pending;
  return (
    <div className="save-bar" data-open={open || undefined}>
      {open ? (
        <>
          {status?.tone === "error" ? (
            <InlineStatus status={status} />
          ) : (
            <span className="save-bar__text">{t("card.unsaved")}</span>
          )}
          <Button variant="ghost" disabled={pending} onClick={onDiscard}>
            {t("card.discard")}
          </Button>
          <SubmitButton
            pending={pending}
            pendingLabel={t("profile.saving")}
            disabled={disabled && !pending}
          >
            {tc("save")}
          </SubmitButton>
        </>
      ) : (
        <InlineStatus status={status} />
      )}
    </div>
  );
}
