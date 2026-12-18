// Deleting the account (#519, with a grace period since GEL-291) or
// deactivating it (GEL-287): which servers stand in the way, and how the
// dialog confirms it is the person.

import { queryOptions, useQuery } from "@tanstack/react-query";

import { ApiError, api, type AccountEnd } from "../api/client.ts";
import { needsReauth } from "../auth/signInMethods.ts";
import {
  endAccount,
  type AccountConfirmation,
  type AccountEnding,
} from "../auth/session.ts";
import type { Server } from "../servers/types.ts";
import { leaveVoice } from "../voice/session.ts";

/** A server the account still owns, as `409 owns_servers` lists it. The
 * server list has no member count, so rows taken from it may lack one. */
export type OwnedServer = { id: string; name: string; member_count?: number };

/** The servers the list says this account owns. */
export function ownedServers(servers: readonly Server[] | undefined) {
  return (servers ?? [])
    .filter((server) => server.role === "owner")
    .map(({ id, name }): OwnedServer => ({ id, name }));
}

/** The servers of a `409 owns_servers`, which outranks the list. */
export function ownedServersOf(error: unknown): OwnedServer[] | null {
  if (!(error instanceof ApiError) || error.code !== "owns_servers")
    return null;
  const raw = error.body.servers;
  if (!Array.isArray(raw)) return [];
  return raw.flatMap((entry: unknown): OwnedServer[] => {
    if (entry === null || typeof entry !== "object") return [];
    const { id, name, member_count } = entry as Record<string, unknown>;
    if (typeof id !== "string" || typeof name !== "string") return [];
    return [
      typeof member_count === "number"
        ? { id, name, member_count }
        : { id, name },
    ];
  });
}

/**
 * `GET /api/me/deletion` (GEL-291): the days a deletion confirmed now waits,
 * and when it is carried out; `due_at` is `null` when that is at once.
 */
export type DeletionTerms = { grace_days: number; due_at: string | null };

export function deletionTermsKey(userId: string) {
  return ["account", "deletion", userId] as const;
}

/** The terms the deletion dialog states, read as it opens. */
export function useDeletionTerms(userId: string, enabled: boolean) {
  return useQuery(
    queryOptions({
      queryKey: deletionTermsKey(userId),
      queryFn: ({ signal }) => api<DeletionTerms>("/me/deletion", { signal }),
      enabled,
    }),
  );
}

/**
 * Deletes or deactivates the account, then leaves as a logout does: the
 * call ends (its session is gone already) and the sign-in page says why,
 * and until when a scheduled deletion can still be undone (`until`).
 */
export async function leaveAccount(
  ending: AccountEnding,
  confirmation: AccountConfirmation,
  navigate: (options: {
    to: "/login";
    search: { reason: AccountEnd; until?: string };
  }) => unknown,
  until: string | null = null,
): Promise<void> {
  await endAccount(ending, confirmation);
  leaveVoice();
  void navigate({
    to: "/login",
    search: until ? { reason: ending.end, until } : { reason: ending.end },
  });
}

/** What the dialog does with a refused deletion or deactivation. */
export type DeletionRefusal =
  | { kind: "owned"; servers: OwnedServer[] }
  | { kind: "reauth" }
  | { kind: "emailWrong" }
  | { kind: "other" };

export function deletionRefusal(error: unknown): DeletionRefusal {
  const servers = ownedServersOf(error);
  if (servers) return { kind: "owned", servers };
  if (needsReauth(error)) return { kind: "reauth" };
  // Any refusal of the address but "required" means it is not this one.
  const email = error instanceof ApiError ? error.fields.email : undefined;
  if (email && email !== "required") return { kind: "emailWrong" };
  return { kind: "other" };
}

/** What the dialog does for each refusal. */
export type DeletionSteps = {
  owned: (servers: OwnedServer[]) => void;
  reauth: () => void;
  emailWrong: () => void;
  other: (error: unknown) => void;
};

/** Hands a refused deletion to the dialog's step for it. */
export function onDeletionRefused(error: unknown, steps: DeletionSteps): void {
  const refusal = deletionRefusal(error);
  switch (refusal.kind) {
    case "owned":
      return steps.owned(refusal.servers);
    case "reauth":
      return steps.reauth();
    case "emailWrong":
      return steps.emailWrong();
    case "other":
      return steps.other(error);
  }
}

/**
 * Submitting the dialog: an empty field is required and sends nothing, and
 * a deletion already on its way is not sent twice. A password is sent as
 * typed, since spaces may be part of it; an address without its spaces.
 */
export function submitDeletion(
  value: string,
  hasPassword: boolean,
  {
    pending,
    required,
    send,
  }: {
    pending: boolean;
    required: () => void;
    send: (confirmation: AccountConfirmation) => void;
  },
): void {
  if (pending) return;
  const email = value.trim();
  if (hasPassword ? value.length === 0 : email.length === 0) {
    required();
    return;
  }
  send(hasPassword ? { password: value } : { email });
}
