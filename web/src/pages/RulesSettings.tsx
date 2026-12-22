// "Regeln" in the server settings (GEL-160): the text, whether members have
// to accept it, and for the owner "Alle erneut fragen".

import { confirmAction } from "../components/confirm.ts";
import { Button } from "../components/ui/Button.tsx";
import { InlineStatus } from "../components/ui/InlineStatus.tsx";
import { Switch } from "../components/ui/Switch.tsx";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import { useT } from "../i18n/catalog.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { useAskRulesAgain, useUpdateServer } from "../servers/queries.ts";
import type { ServerDetail } from "../servers/types.ts";
import { ServerTextForm } from "./ServerTextForm.tsx";

const RULES_MAX = 4000;

export function RulesSettings({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const update = useUpdateServer(server.id);
  const { rules } = server;
  return (
    <>
      <ServerTextForm
        server={server}
        field="rules_text"
        saved={rules?.text ?? ""}
        max={RULES_MAX}
        label={t("rules.label")}
        hint={t("rules.textHint")}
      />
      {rules ? (
        <div className="settings-form">
          <Switch
            label={t("rules.requiredLabel")}
            description={t("rules.requiredHint")}
            checked={rules.required}
            onChange={(event) =>
              update.mutate({ rules_required: event.target.checked })
            }
          />
          {rules.required && server.role === "owner" ? (
            <AskAgain serverId={server.id} />
          ) : null}
        </div>
      ) : null}
    </>
  );
}

function AskAgain({ serverId }: { serverId: string }) {
  const t = useT(serverSettings);
  const askAgain = useAskRulesAgain(serverId);
  const status = useInlineStatus();
  const ask = async () => {
    const confirmed = await confirmAction({
      title: t("rules.askAgainTitle"),
      message: t("rules.askAgainMessage"),
      confirmLabel: t("rules.askAgain"),
      tone: "neutral",
    });
    if (!confirmed) return;
    status.clear();
    askAgain.mutate(undefined, {
      onSuccess: () =>
        status.show({ tone: "success", message: t("rules.askedAgain") }),
    });
  };
  return (
    <div className="settings-actions">
      <Button size="sm" pending={askAgain.isPending} onClick={() => void ask()}>
        {t("rules.askAgain")}
      </Button>
      <InlineStatus status={status.status} />
    </div>
  );
}
