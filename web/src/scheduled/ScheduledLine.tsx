// The line above a conversation's composer: how many scheduled messages wait
// for it and how many could not be sent, and the way to them. It also shows
// where the account may no longer write.

import { ClockIcon } from "../components/Icons.tsx";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { openScheduled } from "./dialogStore.ts";
import { useScheduled } from "./queries.ts";
import "./scheduled.css";

export function ScheduledLine({ channelId }: { channelId: string }) {
  const t = useT(chat);
  const rows = (useScheduled().data ?? []).filter(
    (row) => row.channel_id === channelId,
  );
  const failed = rows.filter((row) => row.failure !== null).length;
  const waiting = rows.length - failed;
  if (rows.length === 0) return null;
  return (
    <div className="lr-scheduled-line">
      <ClockIcon size={14} />
      <p role="status">
        {waiting > 0 ? (
          <span>{t("schedule.waiting", { count: waiting })}</span>
        ) : null}
        {failed > 0 ? (
          <span className="is-failed">
            {t("schedule.failedCount", { count: failed })}
          </span>
        ) : null}
      </p>
      <button type="button" onClick={openScheduled}>
        {t("composer.showUnsent")}
      </button>
    </div>
  );
}
