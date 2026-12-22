import { useMemo, type ReactNode } from "react";

import type { ServerDetail } from "../servers/types.ts";
import { serverLooks } from "./displayName.ts";
import { ServerPeople } from "./shownPerson.ts";

/** Shows the people inside it as they are in the server (GEL-91, GEL-94). */
export function InServer({
  server,
  children,
}: {
  server: Pick<ServerDetail, "members">;
  children: ReactNode;
}) {
  const looks = useMemo(() => serverLooks(server.members), [server.members]);
  return (
    <ServerPeople.Provider value={looks}>{children}</ServerPeople.Provider>
  );
}
