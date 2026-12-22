// What a new member is asked after joining (joinSteps.ts), over the page of
// the server.

import { useEffect, useState } from "react";

import { useSession } from "../auth/session.ts";
import { useRawServer } from "./queries.ts";
import { RolesStep } from "./RoleChoice.tsx";
import { RulesDialog } from "./Rules.tsx";

/**
 * A step waits until the username question is answered and the server's page
 * has rendered: a drawer that page opens after the dialog would take Esc
 * away from it (Chrome).
 */
export function JoinStepHost({ serverId }: { serverId: string }) {
  const named = useSession((state) => state.user?.username_chosen !== false);
  const server = useRawServer(serverId).data;
  const [landed, setLanded] = useState(false);
  const loaded = server !== undefined;
  useEffect(() => {
    if (!loaded) return;
    const frame = requestAnimationFrame(() => setLanded(true));
    return () => cancelAnimationFrame(frame);
  }, [loaded]);
  if (!server) return null;
  const offered = landed && named;
  return (
    <>
      <RulesDialog server={server} offered={offered} />
      <RolesStep server={server} open={offered} />
    </>
  );
}
