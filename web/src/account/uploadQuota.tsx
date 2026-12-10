// "Uploads" in Settings → Konto: how much of today's upload quota is used
// and when it resets (GEL-227), so the limit is no surprise. Deleting files
// gives nothing back, which the section says as well.

import { useQuery } from "@tanstack/react-query";

import { api } from "../api/client.ts";
import { LoadError } from "../components/LoadError.tsx";
import { SkeletonRows } from "../components/ui/Skeleton.tsx";
import { translate, useT } from "../i18n/catalog.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import { formatNumber, formatTime } from "../i18n/format.ts";

/** `GET /api/me/upload-quota`: bytes used today (signed uploads count at
 *  once), the day's limit (`null`: none) and the next UTC midnight. */
export type UploadQuota = {
  used: number;
  limit: number | null;
  resets_at: string;
};

const KIB = 1024;
const MIB = 1024 * KIB;
const GIB = 1024 * MIB;

/** "320 MB", "1 GB", "1,5 GB", "12 KB": whole units below a gigabyte. */
export function formatQuotaBytes(bytes: number): string {
  if (bytes >= GIB)
    return `${formatNumber(bytes / GIB, { maximumFractionDigits: 1, useGrouping: false })} GB`;
  if (bytes >= MIB || bytes === 0)
    return `${formatNumber(Math.round(bytes / MIB), { useGrouping: false })} MB`;
  return `${formatNumber(Math.max(1, Math.round(bytes / KIB)), { useGrouping: false })} KB`;
}

/** "Heute hochgeladen: 320 MB von 1 GB, wird um 01:00 zurückgesetzt". */
export function quotaLine(quota: UploadQuota): string {
  const used = formatQuotaBytes(quota.used);
  if (quota.limit === null)
    return translate(settings, "uploadQuota.unlimited", { used });
  return translate(settings, "uploadQuota.used", {
    used,
    limit: formatQuotaBytes(quota.limit),
    time: formatTime(quota.resets_at),
  });
}

export function UploadQuotaSection({ userId }: { userId: string }) {
  const t = useT(settings);
  const query = useQuery({
    queryKey: ["upload-quota", userId],
    queryFn: ({ signal }) => api<UploadQuota>("/me/upload-quota", { signal }),
  });
  return (
    <section
      className="settings-group settings-action-section"
      aria-labelledby="upload-quota-heading"
    >
      <h3 id="upload-quota-heading" className="settings-group-title">
        {t("uploadQuota.title")}
      </h3>
      {query.data ? (
        <UploadQuotaRows quota={query.data} />
      ) : query.isError ? (
        <LoadError
          message={t("uploadQuota.loadFailed")}
          pending={query.isFetching}
          onRetry={() => void query.refetch()}
        />
      ) : (
        <SkeletonRows count={1} />
      )}
    </section>
  );
}

export function UploadQuotaRows({ quota }: { quota: UploadQuota }) {
  const t = useT(settings);
  return (
    <>
      <p>{quotaLine(quota)}</p>
      <p className="settings-hint">{t("uploadQuota.kept")}</p>
    </>
  );
}
