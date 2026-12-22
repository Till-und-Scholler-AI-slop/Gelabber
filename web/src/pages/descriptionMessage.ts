import type { FieldCode } from "../api/client.ts";
import { translate } from "../i18n/catalog.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";

/** Why the server's description is refused. Only a server in the directory
 * has to have one, so `required` says that. */
export function descriptionMessage(code: FieldCode): string {
  return translate(
    serverSettings,
    code === "required"
      ? "directory.descriptionRequired"
      : code === "too_long"
        ? "directory.descriptionTooLong"
        : "directory.descriptionInvalid",
  );
}
