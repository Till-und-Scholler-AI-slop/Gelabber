// What an operator can do to a server, from the Server page and from a
// report: write to its owner, hand it to a member (GEL-179), take it out of
// the directory or allow it again, block it or lift the block. Each change
// asks first; delisting and blocking ask for a reason and an optional end
// (GEL-176), a transfer for a note. The menus are data, so tests can choose
// their entries.

import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useState } from "react";

import { stampHolds, takeStamp } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import { confirmAction } from "../components/confirm.ts";
import type { MenuEntry } from "../components/rowMenuEntries.ts";
import { notify, notifyError } from "../components/toasts.ts";
import { findCachedDm, useOpenDm } from "../dms/queries.ts";
import { translate } from "../i18n/catalog.ts";
import { operator } from "../i18n/catalogs/operator.ts";
import {
  TransferServerDialog,
  type TransferTarget,
} from "./OwnershipDialogs.tsx";
import * as remote from "./api.ts";
import { ReasonDialog, type ReasonRequest } from "./parts.tsx";
import { useOperatorRefresh } from "./queries.ts";
import type { DirectoryState, MeasureInput, Report } from "./types.ts";

export type ServerTarget = {
  id: string;
  name: string;
  directory: DirectoryState;
  blocked: boolean;
};

export type ServerHandlers = {
  /** Absent when there is nobody to write to (the owner is you). */
  message?: () => void;
  /** Absent where the page does not hand servers over (a report). */
  transfer?: () => void;
  delist: () => void;
  relist: () => void;
  block: () => void;
  unblock: () => void;
};

/** A row's menu on the Server page. */
export function serverMenuEntries(
  server: Pick<ServerTarget, "directory" | "blocked">,
  on: ServerHandlers,
): MenuEntry[] {
  const entries: MenuEntry[] = [];
  if (on.message)
    entries.push({
      kind: "item",
      label: translate(operator, "servers.menu.message"),
      onSelect: on.message,
    });
  if (on.transfer)
    entries.push({
      kind: "item",
      label: translate(operator, "servers.menu.transfer"),
      onSelect: on.transfer,
    });
  if (entries.length > 0) entries.push({ kind: "separator" });
  entries.push(
    server.directory === "delisted"
      ? {
          kind: "item",
          label: translate(operator, "servers.menu.relist"),
          onSelect: on.relist,
        }
      : {
          kind: "item",
          label: translate(operator, "servers.menu.delist"),
          onSelect: on.delist,
        },
    server.blocked
      ? {
          kind: "item",
          label: translate(operator, "servers.menu.unblock"),
          onSelect: on.unblock,
        }
      : {
          kind: "item",
          label: translate(operator, "servers.menu.block"),
          danger: true,
          onSelect: on.block,
        },
  );
  return entries;
}

export type ReportHandlers = {
  /** To the server in the server list, the conversation or the account. */
  open: () => void;
  /** To the server itself or its listing; absent when neither is open to
   * the operator. A server's report only. */
  openServer?: () => void;
  dismiss: () => void;
  /** A server's report only. */
  delist?: () => void;
  block?: () => void;
};

/**
 * A report's menu. An open one is closed without action, or for a server
 * also by taking it out of the directory or blocking it; a closed one only
 * leads to what was reported.
 */
export function reportMenuEntries(
  report: Pick<Report, "status" | "kind" | "server">,
  on: ReportHandlers,
): MenuEntry[] {
  const open: MenuEntry[] = [
    {
      kind: "item",
      label: translate(operator, `reports.menu.open.${report.kind}`),
      onSelect: on.open,
    },
  ];
  if (on.openServer)
    open.push({
      kind: "item",
      label: translate(operator, "reports.menu.openServer"),
      onSelect: on.openServer,
    });
  if (report.status !== "open") return open;
  const entries: MenuEntry[] = [
    ...open,
    { kind: "separator" },
    {
      kind: "item",
      label: translate(operator, "reports.menu.dismiss"),
      onSelect: on.dismiss,
    },
  ];
  if (!report.server || !on.delist || !on.block) return entries;
  entries.push({
    kind: "item",
    label: translate(operator, "servers.menu.delist"),
    onSelect: on.delist,
  });
  if (!report.server.blocked)
    entries.push({
      kind: "item",
      label: translate(operator, "servers.menu.block"),
      danger: true,
      onSelect: on.block,
    });
  return entries;
}

/**
 * Asks, then calls the route, says so, and refetches the area. `false` when
 * the operator said no or the call failed (a toast says which). `gone` is
 * what a `not_found` means; by default the server is gone.
 */
export async function askThenRun({
  title,
  message,
  confirmLabel,
  tone,
  run,
  done,
  failed,
  gone = translate(operator, "toasts.serverGone"),
  refresh,
}: {
  title: string;
  message: string;
  confirmLabel: string;
  tone?: "danger" | "neutral";
  run: () => Promise<unknown>;
  done: string;
  failed: string;
  gone?: string;
  refresh: () => void;
}): Promise<boolean> {
  if (!(await confirmAction({ title, message, confirmLabel, tone })))
    return false;
  try {
    await run();
    notify(done);
    return true;
  } catch (error) {
    notifyError(error, failed, gone);
    return false;
  } finally {
    refresh();
  }
}

export function relistServer(server: ServerTarget, refresh: () => void) {
  const name = server.name;
  return askThenRun({
    title: translate(operator, "dialogs.relistTitle", { name }),
    message: translate(operator, "dialogs.relistMessage"),
    confirmLabel: translate(operator, "servers.menu.relist"),
    tone: "neutral",
    run: () => remote.relistServer(server.id),
    done: translate(operator, "toasts.relisted", { name }),
    failed: translate(operator, "toasts.relistFailed"),
    refresh,
  });
}

export function unblockServer(server: ServerTarget, refresh: () => void) {
  const name = server.name;
  return askThenRun({
    title: translate(operator, "dialogs.unblockTitle", { name }),
    message: translate(operator, "dialogs.unblockMessage"),
    confirmLabel: translate(operator, "servers.menu.unblock"),
    tone: "neutral",
    run: () => remote.unblockServer(server.id),
    done: translate(operator, "toasts.unblocked", { name }),
    failed: translate(operator, "toasts.unblockFailed"),
    refresh,
  });
}

/** The reason field, the end and the official message of a measure's
 * dialog (GEL-176, GEL-191): the person affected reads the reason, so it
 * is required. */
export const measureFields = () =>
  ({
    label: translate(operator, "dialogs.reason"),
    hint: translate(operator, "dialogs.reasonHint"),
    field: "reason",
    required: true,
    until: true,
    officialMessage: true,
  }) as const;

/** What a measure's dialog sends: `message` only when it was asked for. */
export const measureInput = (
  reason: string,
  until: string | null,
  message: boolean,
): MeasureInput => ({ reason, until, ...(message ? { message } : {}) });

/** The dialog that takes a server out of the directory. */
export function delistRequest(
  server: ServerTarget,
  refresh: () => void,
): ReasonRequest {
  const name = server.name;
  return {
    title: translate(operator, "dialogs.delistTitle", { name }),
    message: translate(operator, "dialogs.delistMessage"),
    ...measureFields(),
    confirmLabel: translate(operator, "servers.menu.delist"),
    submit: async (reason, until, message) => {
      try {
        await remote.delistServer(
          server.id,
          measureInput(reason, until, message),
        );
      } finally {
        refresh();
      }
      notify(translate(operator, "toasts.delisted", { name }));
    },
  };
}

/** The dialog that blocks a server. */
export function blockRequest(
  server: ServerTarget,
  refresh: () => void,
): ReasonRequest {
  const name = server.name;
  return {
    title: translate(operator, "dialogs.blockTitle", { name }),
    message: translate(operator, "dialogs.blockMessage"),
    ...measureFields(),
    confirmLabel: translate(operator, "servers.menu.block"),
    danger: true,
    submit: async (reason, until, message) => {
      try {
        await remote.blockServer(
          server.id,
          measureInput(reason, until, message),
        );
      } finally {
        refresh();
      }
      notify(translate(operator, "toasts.blocked", { name }));
    },
  };
}

/**
 * The dialog that closes a report without action: a note is optional.
 * `name` is what was reported: the server, or the person.
 */
export function dismissRequest(
  report: { id: string; name: string },
  refresh: () => void,
): ReasonRequest {
  return {
    title: translate(operator, "dialogs.dismissTitle", { name: report.name }),
    label: translate(operator, "dialogs.dismissNote"),
    field: "note",
    required: false,
    confirmLabel: translate(operator, "reports.menu.dismiss"),
    submit: async (note) => {
      try {
        await remote.resolveReport(report.id, {
          status: "dismissed",
          ...(note ? { note } : {}),
        });
      } finally {
        refresh();
      }
      notify(translate(operator, "toasts.dismissed"));
    },
  };
}

/** Opens (or finds) the conversation with someone and goes there. */
export function useMessagePerson() {
  const me = useSession((state) => state.user?.id);
  const client = useQueryClient();
  const navigate = useNavigate();
  const openDm = useOpenDm();
  return (userId: string) => {
    if (!me || userId === me) return;
    const stamp = takeStamp();
    const go = (id: string) => {
      if (!stampHolds(stamp)) return;
      void navigate({ to: "/d/$channelId", params: { channelId: id } });
    };
    const cached = findCachedDm(client, me, userId);
    if (cached) go(cached.id);
    else openDm.mutate(userId, { onSuccess: (dm) => go(dm.id) });
  };
}

/**
 * The server actions of a page plus the dialogs they open; the page renders
 * `dialog` once. `ask` opens any reason dialog (a report's note).
 */
export function useServerActions() {
  const me = useSession((state) => state.user?.id);
  const refresh = useOperatorRefresh();
  const message = useMessagePerson();
  const [request, setRequest] = useState<ReasonRequest | null>(null);
  const [transferring, setTransferring] = useState<TransferTarget | null>(null);
  /** With the owner (the Server page), the owner can be written to and the
   * server handed over. */
  const handlers = (
    server: ServerTarget,
    ownerId?: string,
  ): ServerHandlers => ({
    message:
      ownerId !== undefined && ownerId !== me
        ? () => message(ownerId)
        : undefined,
    transfer: ownerId !== undefined ? () => setTransferring(server) : undefined,
    delist: () => setRequest(delistRequest(server, refresh)),
    relist: () => void relistServer(server, refresh),
    block: () => setRequest(blockRequest(server, refresh)),
    unblock: () => void unblockServer(server, refresh),
  });
  return {
    handlers,
    refresh,
    ask: setRequest,
    dialog: (
      <>
        <ReasonDialog request={request} onClose={() => setRequest(null)} />
        <TransferServerDialog
          server={transferring}
          onClose={() => setTransferring(null)}
        />
      </>
    ),
  };
}
