// The server's whiteboard (GEL-284) in the call bar of its voice channels:
// a press puts it in front on the stage, or takes it off again.

import { useNavigate, useRouterState } from "@tanstack/react-router";

import { WhiteboardIcon } from "../components/Icons.tsx";
import { useTooltip } from "../components/ui/Tooltip.tsx";
import { useT } from "../i18n/catalog.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { choicesFor, chooseBoard, useStageChoices } from "./stageView.ts";

export function BoardControl({
  serverId,
  channelId,
}: {
  serverId: string;
  channelId: string;
}) {
  const t = useT(servers);
  const navigate = useNavigate();
  const path = `/s/${serverId}/c/${channelId}`;
  const onPage = useRouterState({
    select: (state) => state.location.pathname === path,
  });
  const call = `${serverId}/${channelId}`;
  const chosen = useStageChoices((state) => choicesFor(state, call).board);
  const on = chosen && onPage;
  const tip = useTooltip({
    label: t(on ? "whiteboard.close" : "whiteboard.title"),
  });
  return (
    <>
      <button
        {...tip.trigger}
        type="button"
        aria-pressed={on}
        aria-label={t("whiteboard.title")}
        onClick={() => {
          chooseBoard(call, !on);
          if (!onPage)
            void navigate({
              to: "/s/$serverId/c/$channelId",
              params: { serverId, channelId },
            });
        }}
        className={`voice-control voice-control-compact voice-control-board${on ? " is-on" : ""}`}
      >
        <WhiteboardIcon size={17} />
      </button>
      {tip.tooltip}
    </>
  );
}
