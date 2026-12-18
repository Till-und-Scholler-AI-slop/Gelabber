// Einstellungen → Erweitert (GEL-269): the account's id, which support asks
// for.

import { useSession } from "../auth/session.ts";
import { CopyButton } from "../components/ui/CopyButton.tsx";
import { InlineStatus } from "../components/ui/InlineStatus.tsx";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import { useT } from "../i18n/catalog.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import { copyText } from "../servers/clipboard.ts";

export function AdvancedArea() {
  const t = useT(settings);
  const id = useSession((state) => state.user?.id);
  const { status, show, clear } = useInlineStatus();
  if (!id) return null;
  // The button says "Kopiert"; only a failure needs the line.
  const copy = async (): Promise<boolean> => {
    const done = await copyText(id);
    if (done) clear();
    else show({ tone: "error", message: t("about.app.copyFailed") });
    return done;
  };
  return (
    <section className="settings-group">
      <div className="settings-action-row">
        <div className="settings-action-row__text">
          <span className="settings-action-row__title">
            {t("advanced.accountId")}
          </span>
          <code>{id}</code>
          <span className="settings-hint">{t("advanced.accountId.hint")}</span>
          <InlineStatus status={status} />
        </div>
        <CopyButton variant="secondary" size="sm" onCopy={copy}>
          {t("advanced.accountId.copy")}
        </CopyButton>
      </div>
    </section>
  );
}
