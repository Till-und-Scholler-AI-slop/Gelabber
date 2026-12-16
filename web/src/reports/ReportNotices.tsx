// "Hinweise" at the top of every server's overview (GEL-136): the reports
// of the account that were handled, until each is dismissed.

import { useId } from "react";

import { Button } from "../components/ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { reports } from "../i18n/catalogs/reports.ts";
import {
  noticeText,
  useDismissReportNotice,
  useReportNotices,
} from "./queries.ts";
import "./reports.css";

export function ReportNotices() {
  const t = useT(reports);
  const headingId = useId();
  const { data: notices } = useReportNotices();
  const dismiss = useDismissReportNotice();
  if (!notices?.length) return null;
  return (
    <section className="report-notices" aria-labelledby={headingId}>
      <h2 id={headingId} className="overview-heading">
        {t("notices.title")}
      </h2>
      <ul>
        {notices.map((notice) => (
          <li key={notice.id} className="report-notice">
            <p>{noticeText(notice)}</p>
            <Button
              size="sm"
              variant="ghost"
              disabled={dismiss.isPending && dismiss.variables === notice.id}
              onClick={() => dismiss.mutate(notice.id)}
            >
              {t("notices.dismiss")}
            </Button>
          </li>
        ))}
      </ul>
    </section>
  );
}
