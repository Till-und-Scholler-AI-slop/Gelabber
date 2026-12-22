import type { FieldCode } from "../api/client.ts";
import { translate } from "../i18n/catalog.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";

/** Why the question to who wants to join is refused. */
export function promptMessage(code: FieldCode): string {
  return translate(
    serverSettings,
    code === "too_long" ? "directory.promptTooLong" : "directory.promptInvalid",
  );
}
