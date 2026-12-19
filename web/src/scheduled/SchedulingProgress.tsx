// Under the composer's field while the files of a message being scheduled go
// up: how far, and a way to stop. The draft stays.

import { Button } from "../components/ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";

export function SchedulingProgress({
  percent,
  cancel,
}: {
  percent: number | null;
  cancel: () => void;
}) {
  const t = useT(chat);
  if (percent === null) return null;
  return (
    <div className="lr-composer-scheduling">
      <span>
        {t("attachment.uploadProgress", { percent: String(percent) })}
      </span>
      <Button size="sm" variant="ghost" onClick={cancel}>
        {t("row.cancel")}
      </Button>
    </div>
  );
}
