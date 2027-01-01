// Server settings › Einladungen: the active links, and for the owner whether
// new members need approval (GEL-153).

import { useState } from "react";

import { Avatar } from "../components/Avatar.tsx";
import { latePicture } from "../components/latePicture.ts";
import { confirmAction } from "../components/confirm.ts";
import { InviteDialog } from "../components/InviteDialog.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { RoleChips } from "../components/MemberRoles.tsx";
import { MoreButton } from "../components/MoreButton.tsx";
import { Badge } from "../components/ui/Badge.tsx";
import { Button } from "../components/ui/Button.tsx";
import { CopyIconButton } from "../components/ui/CopyButton.tsx";
import { InlineStatus } from "../components/ui/InlineStatus.tsx";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import { useT } from "../i18n/catalog.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { formatDate } from "../i18n/format.ts";
import { inviteUrl } from "../servers/api.ts";
import { copyText } from "../servers/clipboard.ts";
import { inviteLine } from "../servers/inviteText.ts";
import { can } from "../servers/permissions.ts";
import { useInvites, useRevokeInvite } from "../servers/queries.ts";
import type { Invite, ServerDetail } from "../servers/types.ts";
import { JoinApprovalForm } from "./JoinApproval.tsx";

export function ServerInvites({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const {
    data: invites,
    isPending,
    error,
    isFetching,
    refetch,
  } = useInvites(server.id, true);
  const revoke = useRevokeInvite(server.id);
  const [inviting, setInviting] = useState(false);
  const status = useInlineStatus();
  // When the page opened: "läuft in 6 Tagen ab" needs no live clock.
  const [now] = useState(Date.now);

  // The row's button says "Kopiert"; only a failure needs the line.
  const copy = async (invite: Invite): Promise<boolean> => {
    if (await copyText(inviteUrl(invite.code))) {
      status.clear();
      return true;
    }
    status.show({
      tone: "error",
      message: t("invites.copyFailed", { code: invite.code }),
    });
    return false;
  };
  const askRevoke = async (invite: Invite) => {
    if (
      await confirmAction({
        title: t("invites.revokeTitle"),
        message: t("invites.revokeMessage"),
        confirmLabel: t("invites.revoke"),
      })
    )
      revoke.mutate(invite.code, {
        onSuccess: () =>
          status.show({ tone: "success", message: t("invites.revoked") }),
      });
  };

  return (
    <>
      <div className="settings-actions">
        {can(server, "create_invites") ? (
          <Button variant="primary" onClick={() => setInviting(true)}>
            {t("invites.create")}
          </Button>
        ) : null}
        <InlineStatus status={status.status} />
      </div>
      <InviteDialog
        server={server}
        open={inviting}
        onClose={() => setInviting(false)}
      />
      {isPending ? (
        <p className="settings-hint">{t("invites.loading")}</p>
      ) : error ? (
        <LoadError
          message={t("invites.loadFailed")}
          pending={isFetching}
          onRetry={() => void refetch()}
        />
      ) : !invites || invites.length === 0 ? (
        <p className="settings-hint">{t("invites.empty")}</p>
      ) : (
        <ul className="server-settings-list">
          {invites.map((invite, index) => (
            <InviteRow
              key={invite.code}
              server={server}
              invite={invite}
              now={now}
              lazyPicture={latePicture(index)}
              onCopy={() => copy(invite)}
              onRevoke={() => void askRevoke(invite)}
            />
          ))}
        </ul>
      )}
      {server.role === "owner" ? <JoinApprovalForm server={server} /> : null}
    </>
  );
}

function InviteRow({
  server,
  invite,
  now,
  lazyPicture,
  onCopy,
  onRevoke,
}: {
  server: ServerDetail;
  invite: Invite;
  now: number;
  lazyPicture: boolean;
  onCopy: () => Promise<boolean>;
  onRevoke: () => void;
}) {
  const t = useT(serverSettings);
  const name = invite.creator_name;
  return (
    <li
      className="server-settings-row"
      title={t("invites.created", {
        code: invite.code,
        date: formatDate(invite.created_at, { dateStyle: "medium" }),
      })}
    >
      <Avatar
        id={invite.created_by}
        name={name}
        url={invite.creator_avatar_url}
        decorative
        lazy={lazyPicture}
      />
      <div className="server-settings-row__main">
        <span className="server-settings-row__name">
          {t("invites.linkBy", { name })}
        </span>
        <span className="settings-hint">{inviteLine(invite, now)}</span>
        {server.join_approval && invite.admits_directly ? (
          <Badge>{t("approval.admitsDirectly")}</Badge>
        ) : null}
        <RoleChips server={server} roleIds={invite.role_ids} />
      </div>
      <div className="server-settings-row__actions">
        <CopyIconButton
          size="sm"
          label={t("invites.copy", { name })}
          onCopy={onCopy}
        />
        <MoreButton
          label={t("moreFor", { name: t("invites.linkBy", { name }) })}
          entries={[
            {
              kind: "item",
              label: t("invites.revoke"),
              icon: "trash",
              onSelect: onRevoke,
            },
          ]}
        />
      </div>
    </li>
  );
}
