import { useT } from "../i18n/catalog.ts";
import { discovery } from "../i18n/catalogs/discovery.ts";
import type { ServerDetail } from "../servers/types.ts";

/** "In Entdecken gelistet · Beitritt offen", for every member while strangers
 * find the server there (GEL-168). */
export function ListedNotice({
  server,
  className,
}: {
  server: Pick<ServerDetail, "directory_join_mode">;
  className: string;
}) {
  const t = useT(discovery);
  const mode = server.directory_join_mode;
  return mode ? <p className={className}>{t(`listed.${mode}`)}</p> : null;
}
