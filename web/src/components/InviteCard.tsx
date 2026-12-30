// An invite to this instance in a message: a card under its text, where
// link previews go, to join or open the server from the chat (GEL-310).

import { useNavigate } from "@tanstack/react-router";
import { useMemo, type CSSProperties } from "react";

import { ApiError } from "../api/client.ts";
import { useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { discovery } from "../i18n/catalogs/discovery.ts";
import { inviteCodesIn, ownOrigin } from "../messages/appLinks.ts";
import { bannedReason } from "../servers/inviteCode.ts";
import { openJoinDialog } from "../servers/joinDialog.ts";
import { useInvitePreview, useJoinInvite } from "../servers/queries.ts";
import { tileInitials, tileTone } from "./initials.ts";
import { ServerIconFace } from "./ServerIcon.tsx";
import { notifyError } from "./toasts.ts";
import { Button } from "./ui/Button.tsx";

/** The cards of a message's invites, at most three. */
export function InviteCards({ content }: { content: string }) {
  const codes = useMemo(() => {
    const origin = ownOrigin();
    return origin ? inviteCodesIn(content, origin) : [];
  }, [content]);
  if (codes.length === 0) return null;
  return (
    <div className="lr-invite-cards">
      {codes.map((code) => (
        <InviteCard key={code} code={code} />
      ))}
    </div>
  );
}

/** Why the link itself is no good, from its preview or a join; null for
 * anything else. */
function deadInvite(error: unknown): "banned" | "invalid" | null {
  if (!(error instanceof ApiError)) return null;
  if (error.code === "banned") return "banned";
  return error.code === "not_found" ||
    error.code === "invite_invalid" ||
    error.code === "server_blocked"
    ? "invalid"
    : null;
}

function InviteCard({ code }: { code: string }) {
  const t = useT(chat);
  const ta = useT(auth);
  const td = useT(discovery);
  const navigate = useNavigate();
  const preview = useInvitePreview(code);
  const join = useJoinInvite();
  const open = (serverId: string) =>
    void navigate({ to: "/s/$serverId", params: { serverId } });

  if (preview.isPending)
    return <div className="lr-invite-card is-loading" aria-hidden="true" />;
  const dead = deadInvite(join.error) ?? deadInvite(preview.error);
  if (dead === "banned") {
    const reason = bannedReason(join.error) ?? bannedReason(preview.error);
    return (
      <div className="lr-invite-card is-quiet">
        <span className="lr-invite-card-text">
          <strong>{ta("invite.bannedTitle")}</strong>
          {reason ? <span>{ta("invite.bannedReason", { reason })}</span> : null}
          <span>{ta("invite.bannedLift")}</span>
        </span>
      </div>
    );
  }
  if (dead || !preview.data)
    return (
      <p className="lr-invite-card is-quiet">
        {dead === "invalid"
          ? t("inviteCard.invalid")
          : t("inviteCard.loadFailed")}
      </p>
    );

  const { server, member, approval } = preview.data;
  return (
    <div className="lr-invite-card">
      <span
        aria-hidden="true"
        className="lr-invite-card-tile"
        style={
          {
            "--lr-tile": `var(--lr-tile-${tileTone(server.id)})`,
          } as CSSProperties
        }
      >
        <ServerIconFace
          url={server.icon_url}
          fallback={tileInitials(server.name)}
        />
      </span>
      <span className="lr-invite-card-text">
        <strong>{server.name}</strong>
        <span>{ta("invite.members", { count: server.member_count })}</span>
      </span>
      {member ? (
        <Button size="sm" variant="secondary" onClick={() => open(server.id)}>
          {t("inviteCard.open")}
        </Button>
      ) : approval ? (
        // The dialog has the form, or how the request stands (GEL-153).
        <Button
          size="sm"
          variant={approval.request ? "secondary" : "primary"}
          onClick={() => openJoinDialog(code)}
        >
          {td(
            approval.request === "pending"
              ? "actions.requested"
              : approval.request === "declined"
                ? "actions.declined"
                : "actions.request",
          )}
        </Button>
      ) : (
        <Button
          size="sm"
          variant="primary"
          pending={join.isPending}
          pendingLabel={ta("invite.joining")}
          onClick={() =>
            join.mutate(code, {
              onSuccess: (joined) => open(joined.id),
              onError: (error) => {
                if (!deadInvite(error)) notifyError(error);
              },
            })
          }
        >
          {ta("invite.join")}
        </Button>
      )}
    </div>
  );
}
