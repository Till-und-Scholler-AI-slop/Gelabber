// The rules of a server (GEL-160): the dialog that shows them and takes
// "Akzeptieren", and the strip over the server while the user has not
// accepted them. The dialog opens by itself once per membership and round
// of asking while the app runs; the strip, the overview and the server menu
// open it at any time.

import { useUserId } from "../auth/scope.ts";
import { FileIcon } from "../components/Icons.tsx";
import { Modal } from "../components/Modal.tsx";
import { Button } from "../components/ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { ServerText } from "../pages/ServerText.tsx";
import { joinStep } from "./joinSteps.ts";
import { useAcceptRules } from "./queries.ts";
import { openRules, useRulesState } from "./rulesState.ts";
import { holdSentence } from "./timeout.ts";
import type { Rules, ServerDetail } from "./types.ts";

/** `offered`: the dialog may open by itself. */
export function RulesDialog({
  server,
  offered,
}: {
  server: ServerDetail;
  offered: boolean;
}) {
  const userId = useUserId();
  const { opened, closed } = useRulesState();
  const { rules } = server;
  if (!rules) return null;
  const joined = server.members.find((m) => m.user_id === userId)?.joined_at;
  const round = [userId, server.id, joined, rules.version].join("/");
  const asks = offered && joinStep(server) === "rules" && !closed.has(round);
  return (
    <Dialog
      server={server}
      rules={rules}
      open={opened === server.id || asks}
      onClose={() =>
        useRulesState.setState({
          opened: null,
          closed: new Set([...closed, round]),
        })
      }
    />
  );
}

function Dialog({
  server,
  rules,
  open,
  onClose,
}: {
  server: ServerDetail;
  rules: Rules;
  open: boolean;
  onClose: () => void;
}) {
  const t = useT(servers);
  const tc = useT(common);
  const accept = useAcceptRules(server.id);
  return (
    <Modal
      open={open}
      onClose={onClose}
      title={t("rules.title", { server: server.name })}
      wide
      footer={
        server.needs_rules ? (
          <>
            <Button variant="ghost" onClick={onClose}>
              {t("rules.later")}
            </Button>
            <Button
              variant="primary"
              pending={accept.isPending}
              onClick={() =>
                accept.mutate(rules.version, { onSuccess: onClose })
              }
            >
              {t("rules.accept")}
            </Button>
          </>
        ) : (
          <Button variant="primary" onClick={onClose}>
            {tc("done")}
          </Button>
        )
      }
    >
      <ServerText server={server} text={rules.text} />
    </Modal>
  );
}

/** "Akzeptiere die Regeln, um mitzumachen." with the way to them, until the
 * user accepted. */
export function RulesBanner({
  server,
}: {
  server: Pick<ServerDetail, "id" | "needs_rules">;
}) {
  const t = useT(servers);
  if (!server.needs_rules) return null;
  return (
    <div className="lr-preview-banner">
      <p role="status">{holdSentence({ kind: "rules" })}</p>
      <Button size="sm" onClick={() => openRules(server.id)}>
        {t("rules.show")}
      </Button>
    </div>
  );
}

/** "Regeln" on the overview, on a server that has some. */
export function RulesLink({
  server,
}: {
  server: Pick<ServerDetail, "id" | "rules">;
}) {
  const t = useT(servers);
  if (!server.rules) return null;
  return (
    <Button
      size="sm"
      variant="ghost"
      className="overview-aside"
      icon={<FileIcon size={16} />}
      onClick={() => openRules(server.id)}
    >
      {t("rules.label")}
    </Button>
  );
}
