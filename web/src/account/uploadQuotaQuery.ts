// `GET /api/me/upload-quota`, which the settings section and the composer
// both read (GEL-227, GEL-614).

import { api } from "../api/client.ts";

/** `GET /api/me/upload-quota`: bytes used today (signed uploads count at
 *  once), the day's limit (`null`: none) and the next UTC midnight. Since
 *  v0.20 also the largest file and message in bytes (GEL-614); a server
 *  before v0.20 names neither (`?`: remove in v0.21). */
export type UploadQuota = {
  used: number;
  limit: number | null;
  resets_at: string;
  file_max?: number;
  message_max?: number;
};

/** The quota and limits of `userId`: the settings section and the
 *  composer share one request. */
export function uploadQuotaQuery(userId: string) {
  return {
    queryKey: ["upload-quota", userId],
    queryFn: ({ signal }: { signal: AbortSignal }) =>
      api<UploadQuota>("/me/upload-quota", { signal }),
  };
}
