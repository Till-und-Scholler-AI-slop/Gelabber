// Server settings › Gesperrt: who may not come back (GEL-118), and the links
// a second account could still use (GEL-121).

import { confirmAction } from "../components/confirm.ts";
import { LoadError } from "../components/LoadError.tsx";
import { PresenceAvatar } from "../components/PresenceAvatar.tsx";
import { latePicture } from "../components/latePicture.ts";
import { Button } from "../components/ui/Button.tsx";
import { InlineStatus } from "../components/ui/InlineStatus.tsx";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import { useT } from "../i18n/catalog.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { formatDate } from "../i18n/format.ts";
import { can } from "../servers/permissions.ts";
import {
  useBans,
  useRevokeAllInvites,
  useUnbanMember,
} from "../servers/queries.ts";
import type { ServerDetail } from "../servers/types.ts";

export function ServerBans({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const {
    data: bans,
    isPending,
    error,
    isFetching,
    refetch,
  } = useBans(server.id, true);
  const unban = useUnbanMember(server.id);
  if (isPending) return <p className="settings-hint">{t("bans.loading")}</p>;
  if (error)
    return (
      <LoadError
        message={t("bans.loadFailed")}
        pending={isFetching}
        onRetry={() => void refetch()}
      />
    );
  if (!bans || bans.length === 0)
    return <p className="settings-hint">{t("bans.empty")}</p>;
  return (
    <>
      <ul className="server-settings-list">
        {bans.map((ban, index) => {
          const by = ban.banned_by_name
            ? t("bans.bannedBy", { name: ban.banned_by_name })
            : t("bans.bannedByDeleted");
          return (
            <li key={ban.user_id} className="server-settings-row">
              <PresenceAvatar
                id={ban.user_id}
                name={ban.name}
                url={ban.avatar_url}
                status="x"
                lazy={latePicture(index)}
              />
              <div className="server-settings-row__main">
                <span className="server-settings-row__name">{ban.name}</span>
                <span
                  className="settings-hint server-settings-ban-reason"
                  title={`${by}, ${formatDate(ban.banned_at, { dateStyle: "medium" })}`}
                >
                  {ban.reason || by}
                </span>
              </div>
              <Button
                size="sm"
                onClick={async () => {
                  if (
                    await confirmAction({
                      title: t("bans.unbanTitle", { name: ban.name }),
                      message: t("bans.unbanMessage"),
                      confirmLabel: t("bans.unban"),
                      tone: "neutral",
                    })
                  )
                    unban.mutate(ban.user_id);
                }}
              >
                {t("bans.unban")}
              </Button>
            </li>
          );
        })}
      </ul>
      <p className="settings-hint">{t("bans.hint")}</p>
      {can(server, "manage_server") ? (
        <RevokeAllInvites serverId={server.id} />
      ) : null}
    </>
  );
}

/** "Alle aktiven Einladungslinks widerrufen", after a question, and how
 * many it revoked. */
function RevokeAllInvites({ serverId }: { serverId: string }) {
  const t = useT(serverSettings);
  const revokeAll = useRevokeAllInvites(serverId);
  const status = useInlineStatus();
  const revoke = async () => {
    if (
      !(await confirmAction({
        title: t("bans.revokeInvitesTitle"),
        message: t("bans.revokeInvitesMessage"),
        confirmLabel: t("bans.revokeInvitesConfirm"),
      }))
    )
      return;
    status.clear();
    revokeAll.mutate(undefined, {
      onSuccess: (count) =>
        status.show({
          tone: count > 0 ? "success" : "neutral",
          message:
            count > 0
              ? t("bans.invitesRevoked", { count })
              : t("bans.noInvites"),
        }),
    });
  };
  return (
    <div className="settings-actions">
      <Button
        size="sm"
        pending={revokeAll.isPending}
        pendingLabel={t("bans.revokeInvites")}
        onClick={() => void revoke()}
      >
        {t("bans.revokeInvites")}
      </Button>
      <InlineStatus status={status.status} />
    </div>
  );
}
