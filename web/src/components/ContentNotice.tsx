import { useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useState } from "react";

import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import type { ContentNotice as Notice } from "../servers/contentWarning.ts";
import { channelTag } from "../servers/overview.ts";
import { acknowledgeContent } from "../servers/queries.ts";
import type { ServerDetail } from "../servers/types.ts";
import { Button } from "./ui/Button.tsx";
import { buttonClass } from "./ui/buttonClass.ts";

import "../pages/auth.css";

/** What stands in place of a marked channel or an 18+ server until the user
 * confirms it (GEL-264). */
export function ContentNotice({
  server,
  notice,
}: {
  server: ServerDetail;
  notice: Notice;
}) {
  const t = useT(servers);
  const tc = useT(common);
  const client = useQueryClient();
  const [pending, setPending] = useState(false);
  const confirm = async () => {
    setPending(true);
    await acknowledgeContent(client, server.id, notice);
    setPending(false);
  };
  const channel =
    notice.of === "channel"
      ? server.channels.find((row) => row.id === notice.channelId)
      : undefined;
  return (
    <div className="min-h-0 flex-1 overflow-y-auto px-6 py-10">
      <section className="lr-auth-card mx-auto w-full max-w-sm">
        <h1>{t(`contentNotice.${notice.warning}`)}</h1>
        <p className="auth-lead">
          {channel ? channelTag(channel) : server.name}
        </p>
        <div className="mt-6 flex flex-wrap justify-end gap-2">
          {notice.warning === "adult" ? (
            // Out of what the notice stands before: the channel's server, or
            // a page of no server at all.
            <Link
              {...(channel
                ? { to: "/s/$serverId", params: { serverId: server.id } }
                : { to: "/d" })}
              className={buttonClass({ variant: "ghost" })}
            >
              {tc("back")}
            </Link>
          ) : null}
          <Button
            variant="primary"
            pending={pending}
            onClick={() => void confirm()}
          >
            {t(`contentNotice.${notice.warning}Confirm`)}
          </Button>
        </div>
      </section>
    </div>
  );
}
