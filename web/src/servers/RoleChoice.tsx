// "Rollen wählen" (GEL-163): the roles a server lets its members choose
// themselves, each with its description and a switch that saves at once. It
// opens from the server menu, and once right after joining.

import { useEffect, useState } from "react";

import { useUserId } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { Modal } from "../components/Modal.tsx";
import { RoleDot } from "../components/RoleDot.tsx";
import { Button } from "../components/ui/Button.tsx";
import { Switch } from "../components/ui/Switch.tsx";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { joinStep } from "./joinSteps.ts";
import { useChooseRole, useCloseRoleChoice, useRawServer } from "./queries.ts";
import { selfAssignableRoles } from "./roles.ts";
import { holdSentence, useActiveTimeout } from "./timeout.ts";
import type { ServerDetail } from "./types.ts";
import "./roleChoice.css";

/** The roles of `server` the signed-in user holds, by id. */
function useHeldRoles(server: ServerDetail): ReadonlySet<string> {
  const userId = useUserId();
  return new Set(
    server.members.find((member) => member.user_id === userId)?.role_ids,
  );
}

function RoleChoices({ server }: { server: ServerDetail }) {
  const t = useT(servers);
  const choose = useChooseRole(server.id);
  const held = useHeldRoles(server);
  const timeout = useActiveTimeout(server.timeout_until);
  const roles = selfAssignableRoles(server);
  if (roles.length === 0)
    return <p className="role-choice__note">{t("roleChoice.none")}</p>;
  return (
    <>
      <p className="role-choice__note">
        {timeout
          ? holdSentence({ kind: "timeout", until: timeout })
          : t("roleChoice.text")}
      </p>
      <div className="role-choice">
        {roles.map((role) => (
          <Switch
            key={role.id}
            className="role-choice__row"
            label={
              <span className="role-choice__name">
                <RoleDot color={role.color} />
                {role.name}
              </span>
            }
            description={role.description}
            checked={held.has(role.id)}
            disabled={timeout !== null}
            onChange={(event) =>
              choose.mutate({ roleId: role.id, chosen: event.target.checked })
            }
          />
        ))}
      </div>
    </>
  );
}

/** The picker the server menu opens. */
export function RoleChoiceDialog({
  server,
  open,
  onClose,
}: {
  server: ServerDetail;
  open: boolean;
  onClose: () => void;
}) {
  const t = useT(servers);
  const tc = useT(common);
  return (
    <Modal
      open={open}
      onClose={onClose}
      title={t("roleChoice.title")}
      footer={
        <Button variant="primary" onClick={onClose}>
          {tc("done")}
        </Button>
      }
    >
      <RoleChoices server={server} />
    </Modal>
  );
}

/**
 * The step after joining, once per membership. It waits until the username
 * question is answered and the server's page has rendered: a drawer that
 * page opens after the dialog would take Esc away from it (Chrome).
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
  return server ? <RolesStep server={server} open={landed && named} /> : null;
}

function RolesStep({ server, open }: { server: ServerDetail; open: boolean }) {
  const t = useT(servers);
  const tc = useT(common);
  const userId = useUserId();
  const close = useCloseRoleChoice(server.id);
  const held = useHeldRoles(server);
  const joined = server.members.find((m) => m.user_id === userId)?.joined_at;
  // The membership whose step was closed here: a read that crossed the
  // close must not bring it back.
  const [closed, setClosed] = useState<string | undefined>();
  const done = () => {
    setClosed(joined);
    close.mutate();
  };
  const chose = selfAssignableRoles(server).some((role) => held.has(role.id));
  return (
    <Modal
      open={
        open &&
        joined !== undefined &&
        joined !== closed &&
        joinStep(server) === "roles"
      }
      onClose={done}
      title={t("roleChoice.title")}
      footer={
        <Button variant={chose ? "primary" : "secondary"} onClick={done}>
          {chose ? tc("done") : t("roleChoice.skip")}
        </Button>
      }
    >
      <RoleChoices server={server} />
    </Modal>
  );
}
