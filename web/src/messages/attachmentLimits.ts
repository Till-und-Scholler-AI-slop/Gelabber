// The server's attachment limits for the composer (GEL-614).

import { useQuery } from "@tanstack/react-query";

import {
  type UploadQuota,
  uploadQuotaQuery,
} from "../account/uploadQuotaQuery.ts";
import { type AttachmentLimits, DEFAULT_ATTACHMENT_LIMITS } from "./rules.ts";

/** The limits an upload quota answer names; the defaults for a server
 *  before v0.20, which names none (remove in v0.21). */
export function limitsOf(quota: UploadQuota): AttachmentLimits {
  return {
    file: quota.file_max ?? DEFAULT_ATTACHMENT_LIMITS.file,
    message: quota.message_max ?? DEFAULT_ATTACHMENT_LIMITS.message,
  };
}

/** The limits of the server `userId` is signed in to. Until its answer
 *  arrives, or when it fails, the defaults; the server still refuses what
 *  is over its own. */
export function useAttachmentLimits(userId: string): AttachmentLimits {
  const query = useQuery({
    ...uploadQuotaQuery(userId),
    enabled: userId !== "",
    select: limitsOf,
  });
  return query.data ?? DEFAULT_ATTACHMENT_LIMITS;
}
