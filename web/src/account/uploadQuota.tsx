// "Uploads" in Settings → Sicherheit: how much of today's upload quota is used
// and when it resets (GEL-227), so the limit is no surprise. Deleting files
// gives nothing back, which the section says as well.

import { useQuery } from "@tanstack/react-query";

import { ActionRow } from "../components/ActionRow.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { SkeletonRows } from "../components/ui/Skeleton.tsx";
import { translate, useT } from "../i18n/catalog.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import { formatTime, formatWholeBytes } from "../i18n/format.ts";
import { type UploadQuota, uploadQuotaQuery } from "./uploadQuotaQuery.ts";

/** "Heute hochgeladen: 320 MB von 1 GB, wird um 01:00 zurückgesetzt". */
export function quotaLine(quota: UploadQuota): string {
  const used = formatWholeBytes(quota.used);
  if (quota.limit === null)
    return translate(settings, "uploadQuota.unlimited", { used });
  return translate(settings, "uploadQuota.used", {
    used,
    limit: formatWholeBytes(quota.limit),
    time: formatTime(quota.resets_at),
  });
}

export function UploadQuotaRow({ userId }: { userId: string }) {
  const t = useT(settings);
  const query = useQuery(uploadQuotaQuery(userId));
  return query.data ? (
    <ActionRow
      setting="uploads"
      title={t("uploadQuota.title")}
      hint={quotaLine(query.data)}
    />
  ) : (
    <li>
      {query.isError ? (
        <LoadError
          message={t("uploadQuota.loadFailed")}
          pending={query.isFetching}
          onRetry={() => void query.refetch()}
        />
      ) : (
        <SkeletonRows count={1} />
      )}
    </li>
  );
}
