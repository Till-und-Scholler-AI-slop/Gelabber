import { useMemo, type ReactNode } from "react";

import type { ServerDetail } from "../servers/types.ts";
import { serverNicknames } from "./displayName.ts";
import { ServerNames } from "./shownPerson.ts";

/** Shows the people inside it by the server's nicknames (GEL-91). */
export function InServer({
  server,
  children,
}: {
  server: Pick<ServerDetail, "members">;
  children: ReactNode;
}) {
  const nicknames = useMemo(
    () => serverNicknames(server.members),
    [server.members],
  );
  return (
    <ServerNames.Provider value={nicknames}>{children}</ServerNames.Provider>
  );
}
