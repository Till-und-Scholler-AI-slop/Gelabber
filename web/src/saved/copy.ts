// What this device kept (sync.ts), told from what the server answered.

/** What the cache holds, or a query's result, as far as these need it. */
type Read = { data: unknown; dataUpdatedAt: number };

/** Whether it shows what this device kept: the server has not answered yet,
 * so rows may be missing, changed or deleted. */
export function isSavedCopy({ data, dataUpdatedAt }: Read): boolean {
  return data !== undefined && dataUpdatedAt === 0;
}

/** Whether a row missing from the list is gone: the server said what is in
 * it, or could not. A saved list leaves rows out (rows.ts), and others are
 * newer than it. */
export function listSettled(list: Read & { isError: boolean }): boolean {
  return list.isError || (list.data !== undefined && !isSavedCopy(list));
}
