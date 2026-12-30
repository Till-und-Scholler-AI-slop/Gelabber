import { useNavigate } from "@tanstack/react-router";
import { useId } from "react";

import { CloseIcon } from "../components/Icons.tsx";
import { InviteLinkPanel } from "../components/InviteDialog.tsx";
import { Button } from "../components/ui/Button.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { useT } from "../i18n/catalog.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { useFirstSteps } from "../servers/firstSteps.ts";
import { can } from "../servers/permissions.ts";
import { channelOrder } from "../servers/rows.ts";
import type { ServerDetail } from "../servers/types.ts";
import { canJoinVoice, joinCall } from "../voice/joinChannel.ts";
import { useVoice } from "../voice/session.ts";
import { currentCall } from "../voice/watchLive.ts";

/** A new server's first steps: into its room, and the link for the others. */
export function FirstSteps({ server }: { server: ServerDetail }) {
  const t = useT(servers);
  const heading = useId();
  const navigate = useNavigate();
  const call = useVoice(currentCall);
  const { shown, hide } = useFirstSteps(server);
  if (!shown) return null;
  const room = channelOrder(server).find((row) => row.kind === "voice");
  const enter = (channelId: string, channelName: string) => {
    void navigate({
      to: "/s/$serverId/c/$channelId",
      params: { serverId: server.id, channelId },
    });
    joinCall({ serverId: server.id, channelId, channelName });
  };
  return (
    <section className="overview-steps" aria-labelledby={heading}>
      <div className="overview-steps__head">
        <h2 id={heading}>{t("firstSteps.title")}</h2>
        <IconButton
          size="sm"
          label={t("firstSteps.hide")}
          icon={<CloseIcon size={16} />}
          onClick={hide}
        />
      </div>
      {room && canJoinVoice(server) && call !== `${server.id}/${room.id}` ? (
        <Button variant="primary" onClick={() => enter(room.id, room.name)}>
          {t("firstSteps.enter", { room: room.name })}
        </Button>
      ) : null}
      {can(server, "create_invites") ? (
        <InviteLinkPanel server={server} bare />
      ) : null}
    </section>
  );
}
