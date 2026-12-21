// "Melden" beside "Blockieren" on someone else's profile (GEL-131).

import { Button } from "../components/ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { reports } from "../i18n/catalogs/reports.ts";
import { openReport } from "./reportTarget.ts";

export function ReportButton({
  userId,
  name,
  server,
}: {
  userId: string;
  name: string;
  /** The server the profile is open in. */
  server?: string;
}) {
  const t = useT(reports);
  return (
    <Button
      size="sm"
      variant="ghost"
      onClick={() => openReport({ kind: "account", id: userId, name, server })}
    >
      {t("action.report")}
    </Button>
  );
}
