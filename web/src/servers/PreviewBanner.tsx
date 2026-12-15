// The strip over a server's workspace while it is previewed as a role
// (GEL-110): "Vorschau als {Rolle}", and "Beenden", which ends the preview
// and goes back to Server settings › Rollen with that role chosen. A role
// that went ends the preview too.

import { useNavigate } from "@tanstack/react-router";
import { useEffect } from "react";

import { Button } from "../components/ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { roles as rolesCatalog } from "../i18n/catalogs/roles.ts";
import { formatList } from "../i18n/format.ts";
import { endPreview, usePreview } from "./preview.ts";
import { BASE_ROLE, rolesOf } from "./roles.ts";
import type { ServerDetail } from "./types.ts";

declare module "@tanstack/history" {
  interface HistoryState {
    /** The role Server settings › Rollen opens on (GEL-110). */
    rolesEditor?: string;
  }
}

export function PreviewBanner({
  server,
}: {
  server: Pick<ServerDetail, "id" | "roles">;
}) {
  const tr = useT(rolesCatalog);
  const navigate = useNavigate();
  const preview = usePreview(server.id);
  const gone =
    preview !== null &&
    preview.roles.some((id) => !server.roles.some((role) => role.id === id));
  useEffect(() => {
    if (gone) endPreview(server.id);
  }, [gone, server.id]);
  if (!preview || gone) return null;
  const names = rolesOf({ role_ids: preview.roles }, server).map((r) => r.name);
  const end = () => {
    endPreview(server.id);
    void navigate({
      to: "/s/$serverId/settings",
      params: { serverId: server.id },
      hash: "server-settings-rollen",
      // The settings page goes to the section itself, inside its scroller.
      hashScrollIntoView: false,
      state: (state) => ({
        ...state,
        rolesEditor: preview.roles[0] ?? BASE_ROLE,
      }),
    });
  };
  return (
    <div className="lr-preview-banner">
      <p role="status">
        {tr("preview.as", {
          role: names.length > 0 ? formatList(names) : tr("base"),
        })}
      </p>
      <Button size="sm" onClick={end}>
        {tr("preview.end")}
      </Button>
    </div>
  );
}
