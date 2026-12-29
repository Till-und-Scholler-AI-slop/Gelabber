// The server's attachment limits for the composer (GEL-614).

import { useQuery } from "@tanstack/react-query";

import {
  type UploadQuota,
  uploadQuotaQuery,
} from "../account/uploadQuotaQuery.ts";
import { type AttachmentLimits, DEFAULT_ATTACHMENT_LIMITS } from "./rules.ts";

const limitsOf = (quota: UploadQuota): AttachmentLimits => ({
  file: quota.file_max,
  message: quota.message_max,
});

/** The limits change only when the operator restarts the API with others. */
const LIMITS_STALE_MS = 5 * 60_000;

/** The limits of the server `userId` is signed in to. Until its answer
 *  arrives, or when it fails, the defaults; the server still refuses what
 *  is over its own. */
export function useAttachmentLimits(userId: string): AttachmentLimits {
  const query = useQuery({
    ...uploadQuotaQuery(userId),
    enabled: userId !== "",
    select: limitsOf,
    staleTime: LIMITS_STALE_MS,
  });
  return query.data ?? DEFAULT_ATTACHMENT_LIMITS;
}
