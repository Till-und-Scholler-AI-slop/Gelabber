import { useNavigate } from "@tanstack/react-router";
import { useId, useState } from "react";

import { CheckIcon } from "../components/Icons.tsx";
import { InviteDialog } from "../components/InviteDialog.tsx";
import { ChannelDialog } from "../components/ServerDialogs.tsx";
import { Button } from "../components/ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { useFirstSteps, type FirstStep } from "../servers/firstSteps.ts";
import type { ServerDetail } from "../servers/types.ts";

const LABEL = {
  invite: "firstSteps.invite",
  picture: "firstSteps.picture",
  welcome: "welcomeText.add",
  channel: "firstSteps.channel",
  settings: "firstSteps.settings",
} as const satisfies Record<FirstStep, string>;

/** "Erste Schritte" (GEL-115): each step opens the place where it is done. */
export function FirstSteps({ server }: { server: ServerDetail }) {
  const t = useT(servers);
  const heading = useId();
  const navigate = useNavigate();
  const { steps, hide } = useFirstSteps(server);
  const [open, setOpen] = useState<"invite" | "channel" | null>(null);
  const close = () => setOpen(null);
  const settings = (hash?: string) =>
    void navigate({
      to: "/s/$serverId/settings",
      params: { serverId: server.id },
      hash,
    });
  const start: Record<FirstStep, () => void> = {
    invite: () => setOpen("invite"),
    picture: () => settings("server-settings-allgemein"),
    welcome: () => settings("server-settings-allgemein"),
    channel: () => setOpen("channel"),
    settings: () => settings(),
  };
  return (
    <>
      {steps ? (
        <section className="overview-steps" aria-labelledby={heading}>
          <div className="overview-steps__head">
            <h2 id={heading}>{t("firstSteps.title")}</h2>
            <Button size="sm" variant="ghost" onClick={hide}>
              {t("firstSteps.hide")}
            </Button>
          </div>
          <ul className="overview-steps__list">
            {steps.map(({ step, done }) => (
              <li key={step}>
                <button
                  type="button"
                  className={`overview-step ${done ? "is-done" : ""}`}
                  aria-label={
                    done
                      ? `${t(LABEL[step])} ${t("firstSteps.done")}`
                      : undefined
                  }
                  onClick={start[step]}
                >
                  <span className="overview-step__tick" aria-hidden="true">
                    {done ? <CheckIcon size={12} /> : null}
                  </span>
                  {t(LABEL[step])}
                </button>
              </li>
            ))}
          </ul>
        </section>
      ) : null}
      {/* Outside the list: the last step done takes the list away, not the
          dialog it was done in. */}
      <InviteDialog server={server} open={open === "invite"} onClose={close} />
      <ChannelDialog
        server={server}
        state={open === "channel" ? { mode: "create", categoryId: null } : null}
        onClose={close}
      />
    </>
  );
}
