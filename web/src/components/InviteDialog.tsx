// "Einladen": opens straight onto a working link, one click from the
// clipboard, the share sheet or a friend's direct messages. Any member may
// invite; expiry, use limits and the roles a link gives (GEL-127) sit behind
// a disclosure.

import { useRouterState } from "@tanstack/react-router";
import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";

import { useUserId } from "../auth/scope.ts";
import { errorText } from "../auth/errorText.ts";
import { translate, useT } from "../i18n/catalog.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { inviteUrl, listOwnInvites } from "../servers/api.ts";
import { canShare, copyText, share } from "../servers/clipboard.ts";
import {
  dismissInvitePrompt,
  useInvitePrompt,
} from "../servers/invitePrompt.ts";
import {
  DEFAULT_INVITE_TERMS,
  expiryOptions,
  inviteInput,
  rolesNote,
  sameTerms,
  termsSummary,
  usesOptions,
  type InviteTerms,
} from "../servers/inviteTerms.ts";
import { inviteLine } from "../servers/inviteText.ts";
import {
  useCreateInvite,
  useRawServer,
  useRevokeInvite,
  useServerSafety,
} from "../servers/queries.ts";
import { actorIn, linkRoles, toggleId } from "../servers/roles.ts";
import type { Invite, ServerRole } from "../servers/types.ts";
import { ChevronIcon, ShareIcon } from "./Icons.tsx";
import { InviteFriends } from "./InviteFriends.tsx";
import {
  inviteSession,
  type InviteSession,
  revokesSettled,
  trackRevoke,
} from "./inviteSession.ts";
import { LoadError } from "./LoadError.tsx";
import { Modal } from "./Modal.tsx";
import { RoleDot } from "./RoleDot.tsx";
import { Button } from "./ui/Button.tsx";
import { Checkbox } from "./ui/Checkbox.tsx";
import { Strip } from "./ui/Strip.tsx";
import { CopyButton } from "./ui/CopyButton.tsx";
import { InlineStatus } from "./ui/InlineStatus.tsx";
import { Input } from "./ui/Input.tsx";
import { useInlineStatus } from "./ui/useInlineStatus.ts";
import "./invite.css";

type InviteServer = { id: string; name: string };

export function InviteDialog({
  server,
  open,
  onClose,
}: {
  server: InviteServer;
  open: boolean;
  onClose: () => void;
}) {
  const t = useT(servers);
  return (
    <Modal
      open={open}
      onClose={onClose}
      title={t("invite.title", { server: server.name })}
    >
      {open ? <InviteLinkPanel server={server} /> : null}
    </Modal>
  );
}

/**
 * The invite dialog a new server opens with (`promptInvite`). It waits until
 * the server's page has rendered: a drawer that page opens after the dialog
 * would take Esc away from it (Chrome).
 */
export function InvitePromptHost() {
  const userId = useUserId();
  const prompt = useInvitePrompt((state) => state.prompt);
  const id = prompt && prompt.userId === userId ? prompt.id : null;
  const landed = useRouterState({
    select: (state) =>
      id !== null &&
      state.status === "idle" &&
      (state.location.pathname === `/s/${id}` ||
        state.location.pathname.startsWith(`/s/${id}/`)),
  });
  const [shown, setShown] = useState<string | null>(null);
  useEffect(() => {
    if (!landed || id === null) return;
    const frame = requestAnimationFrame(() => setShown(id));
    return () => cancelAnimationFrame(frame);
  }, [landed, id]);
  if (!prompt || id === null || shown !== id) return null;
  const close = () => {
    dismissInvitePrompt();
    // What created the server is gone; carry on in the server's page.
    requestAnimationFrame(() => {
      if (document.activeElement === document.body)
        document
          .getElementById("workspace-content")
          ?.focus({ preventScroll: true });
    });
  };
  return <InviteDialog key={prompt.id} server={prompt} open onClose={close} />;
}

/**
 * Shows a link ready to copy as it mounts: the caller's own link from
 * before with the chips' terms, else a new one. Changing the terms does the
 * same, "Neuer Link" always makes one. A link made here is revoked when it is
 * replaced or the dialog closes unless a copy, share or send of it was started
 * or someone joined through it, since others may be holding it; a link from
 * before is never revoked
 * (inviteSession.ts).
 */
export function InviteLinkPanel({
  server,
  bare = false,
}: {
  server: InviteServer;
  /** The link and its copy button alone, on a page of other things. */
  bare?: boolean;
}) {
  const t = useT(servers);
  const userId = useUserId();
  const detail = useRawServer(server.id).data;
  const offered = detail ? linkRoles(actorIn(detail, userId), detail) : [];
  const create = useCreateInvite(server.id);
  const revoke = useRevokeInvite(server.id);
  // `terms` is what the chips ask for; `current` the link on screen, the
  // terms it was made with, which differ while a new link is on its way, and
  // whether this dialog made it (false: an own link from before).
  const [terms, setTerms] = useState<InviteTerms>(DEFAULT_INVITE_TERMS);
  const [current, setCurrent] = useState<{
    invite: Invite;
    terms: InviteTerms;
    made: boolean;
  } | null>(null);
  const invite = current?.invite ?? null;
  // A link from before says what is left of it, as of the dialog's opening.
  const [now] = useState(Date.now);
  const started = useRef(false);
  const { status, show } = useInlineStatus();
  const mutations = useRef({
    create: create.mutateAsync,
    revoke: revoke.mutateAsync,
  });
  useLayoutEffect(() => {
    mutations.current = {
      create: create.mutateAsync,
      revoke: revoke.mutateAsync,
    };
  });
  const session = useRef<InviteSession | null>(null);

  // One link per opening; the ref also covers StrictMode's second mount.
  useEffect(() => {
    session.current ??= inviteSession({
      // After the revokes of a dialog that just closed: its unused link
      // must not come back as one "from before".
      own: () =>
        revokesSettled(server.id).then(() => listOwnInvites(server.id)),
      create: (next) => mutations.current.create(inviteInput(next)),
      // Someone may have joined through it without a copy made here: the
      // overview's first steps go as the first member comes.
      revoke: (code) =>
        trackRevoke(
          server.id,
          listOwnInvites(server.id).then((own) =>
            own.some((link) => link.code === code && link.uses > 0)
              ? undefined
              : mutations.current.revoke(code),
          ),
        ),
      shown: (link, next, replaced, made) => {
        setCurrent({ invite: link, terms: next, made });
        if (replaced && made)
          show({
            tone: "neutral",
            message: translate(servers, "invite.newLink", {
              terms: termsSummary(next),
            }),
          });
        // A status about the link before would hide this one's terms.
        else if (replaced) show(null);
      },
      // Shown from `create.error`; the chips go back to the link shown.
      failed: (shownTerms) => {
        if (shownTerms) setTerms(shownTerms);
      },
    });
    const links = session.current;
    links.open();
    if (!started.current) {
      started.current = true;
      links.request(DEFAULT_INVITE_TERMS, false);
    }
    return () => links.close();
  }, [show, server.id]);

  const changeTerms = (change: Partial<InviteTerms>) => {
    const next = { ...terms, ...change };
    // Without a role that was deleted, or that the user may no longer give,
    // since it was checked: the server would refuse the link.
    next.roles = next.roles.filter((id) => offered.some((r) => r.id === id));
    setTerms(next);
    session.current?.request(next, true);
  };
  // A link for the chips' terms is still to come.
  const making =
    current === null || create.isPending || !sameTerms(current.terms, terms);

  const link = invite ? inviteUrl(invite.code) : "";
  // A link from before may be nearly spent: it says what is left of it.
  const summary =
    current && !current.made
      ? [inviteLine(current.invite, now), rolesNote(current.terms)]
          .filter(Boolean)
          .join(", ")
      : termsSummary(current?.terms ?? terms);

  const copy = async (): Promise<boolean> => {
    if (making) {
      show({ tone: "neutral", message: t("invite.making") });
      return false;
    }
    // Taken from the start: the dialog may close before the copy settles.
    session.current?.handOut();
    if (await copyText(link)) {
      show({
        tone: "success",
        message: t("invite.copied", { terms: summary }),
      });
      return true;
    }
    show({
      tone: "error",
      message: t("invite.copyFailed"),
    });
    return false;
  };

  if (!invite && create.isError) {
    return (
      <LoadError
        message={t("invite.createFailed", {
          reason: errorText(create.error),
        })}
        pending={create.isPending}
        onRetry={() => session.current?.request(terms, false)}
      />
    );
  }

  const row = (
    <div className="invite-panel__link">
      <Input
        readOnly
        value={making ? t("invite.making") : link}
        aria-label={t("invite.linkLabel")}
        aria-busy={making || undefined}
        onFocus={(event) => event.currentTarget.select()}
        onCopy={() => session.current?.handOut()}
        className="invite-panel__url"
      />
      {/* The status line below says it, with the link's terms. */}
      <CopyButton
        variant={bare ? "secondary" : "primary"}
        onCopy={copy}
        announce={bare}
        initialFocus={!bare}
      >
        {t("invite.copy")}
      </CopyButton>
    </div>
  );
  if (bare) return row;
  return (
    <div className="invite-panel">
      {row}
      <div className="invite-panel__status">
        <InlineStatus status={status} />
        {status ? null : <span className="invite-panel__terms">{summary}</span>}
      </div>
      {detail?.join_approval && invite && !invite.admits_directly ? (
        <p className="ui-hint">{t("invite.leadsToRequest")}</p>
      ) : null}
      {invite ? (
        <div className="invite-panel__actions">
          {canShare() ? (
            <Button
              icon={<ShareIcon size={16} />}
              onClick={() => {
                if (making) return;
                // Taken as the sheet opens: closing the dialog behind it must
                // not revoke the link being shared.
                session.current?.handOut();
                void share({
                  title: t("invite.shareTitle", { server: server.name }),
                  text: t("invite.shareText", { server: server.name }),
                  url: link,
                });
              }}
            >
              {t("invite.share")}
            </Button>
          ) : null}
          <Button
            disabled={making}
            onClick={() => session.current?.fresh(terms)}
          >
            {t("invite.fresh")}
          </Button>
        </div>
      ) : null}
      {create.isError && invite ? (
        <p role="alert" className="ui-field-error">
          {t("invite.replaceFailed")}
        </p>
      ) : null}
      <details className="invite-panel__terms-editor">
        <summary>
          {t("invite.termsEditor")}
          <ChevronIcon size={14} />
        </summary>
        <div className="invite-panel__chips">
          <span className="invite-panel__caps">{t("invite.expiresAfter")}</span>
          <Strip
            label={t("invite.expiresAfter")}
            options={expiryOptions()}
            value={terms.expiry}
            onChange={(expiry) => changeTerms({ expiry })}
          />
          <span className="invite-panel__caps">{t("invite.usesLabel")}</span>
          <Strip
            label={t("invite.usesLabel")}
            options={usesOptions()}
            value={terms.uses}
            onChange={(uses) => changeTerms({ uses })}
          />
          {offered.length > 0 ? (
            <InviteRoles
              serverId={server.id}
              offered={offered}
              value={terms.roles}
              onChange={(roles) => changeTerms({ roles })}
            />
          ) : null}
        </div>
      </details>
      <InviteFriends
        serverId={server.id}
        link={making || !link ? null : link}
        onSend={() => session.current?.handOut()}
      />
    </div>
  );
}

/** "Rollen vergeben" (GEL-127): the roles whoever joins through the link
 * gets, and what that means once one is checked. */
function InviteRoles({
  serverId,
  offered,
  value,
  onChange,
}: {
  serverId: string;
  offered: readonly ServerRole[];
  value: readonly string[];
  onChange: (roles: string[]) => void;
}) {
  const t = useT(servers);
  const labelId = useId();
  const given = value.length > 0;
  const { data: safety } = useServerSafety(serverId, given);
  const waits =
    safety !== undefined &&
    (safety.wait_minutes !== null || safety.min_account_age_days !== null);
  // A role members pick does not spare them the wait (GEL-163).
  const counts = offered.some(
    (role) => value.includes(role.id) && !role.self_assignable,
  );
  return (
    <>
      <span id={labelId} className="invite-panel__caps">
        {t("invite.roles")}
      </span>
      <div
        role="group"
        aria-labelledby={labelId}
        className="invite-panel__roles"
      >
        {offered.map((role) => (
          <Checkbox
            key={role.id}
            label={
              <span className="invite-panel__role">
                <RoleDot color={role.color} />
                {role.name}
              </span>
            }
            checked={value.includes(role.id)}
            onChange={() => onChange(toggleId(value, role.id))}
          />
        ))}
      </div>
      <div role="status" className="invite-panel__roles-note">
        {given ? <p>{t("invite.rolesWarning")}</p> : null}
        {counts && waits ? <p>{t("invite.rolesNoWait")}</p> : null}
      </div>
    </>
  );
}
