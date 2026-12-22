const TMP_PREFIX = "tmp:";

/** A row that exists only in this tab until the API confirms it. */
export const isPendingId = (id: string): boolean => id.startsWith(TMP_PREFIX);

export const pendingId = (uuid: string): string => TMP_PREFIX + uuid;
