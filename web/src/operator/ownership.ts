// What the operator dialogs that delete an account or hand a server over
// (GEL-179) hold, and the request each turns into once it is complete.

import { ApiError } from "../api/client.ts";
import { REASON_MAX } from "./parts.tsx";
import type {
  DeleteAccountInput,
  ServerChoice,
  TransferServerInput,
} from "./types.ts";

/** What becomes of one server of the account; `to` until a member is
 * picked is `null`. */
export type ServerDecision =
  { action: "delete" } | { action: "transfer"; to: string | null };

export type DeletionDraft = {
  email: string;
  note: string;
  /** By server id; a server without an entry is undecided. */
  decisions: Readonly<Record<string, ServerDecision>>;
};

/** Whether the typed address is the account's, as the API compares it
 * (spaces around and letter case do not count). */
export function addressMatches(typed: string, email: string): boolean {
  return typed.trim().toLowerCase() === email.toLowerCase();
}

function noteOf(raw: string): string | null {
  const note = raw.trim();
  return note && note.length <= REASON_MAX ? note : null;
}

/**
 * The deletion request, or `null` while something is missing: the
 * account's address, a note, a decision for every server it owns and a
 * member for every transfer.
 */
export function deletionBody(
  email: string,
  owned: readonly { id: string }[],
  draft: DeletionDraft,
): DeleteAccountInput | null {
  const note = noteOf(draft.note);
  if (!addressMatches(draft.email, email) || note === null) return null;
  const servers: ServerChoice[] = [];
  for (const { id } of owned) {
    const decision = draft.decisions[id];
    if (!decision) return null;
    if (decision.action === "delete") servers.push({ id, action: "delete" });
    else if (decision.to === null) return null;
    else servers.push({ id, action: "transfer", to: decision.to });
  }
  return { email: draft.email.trim(), note, servers };
}

/** The transfer request, or `null` until a member is picked and a note
 * written. */
export function transferBody(
  to: string | null,
  note: string,
): TransferServerInput | null {
  const text = noteOf(note);
  return to === null || text === null ? null : { user_id: to, note: text };
}

/** What a refused deletion means for the dialog. */
export type DeletionRefusal =
  /** The servers changed meanwhile: they reload and want deciding again. */
  | "servers"
  /** A picked member can no longer take a server over. */
  | "member"
  | "email"
  | "other";

export function deletionRefusal(error: unknown): DeletionRefusal {
  if (!(error instanceof ApiError)) return "other";
  if (error.code === "owns_servers") return "servers";
  if (error.fields.servers === "not_member") return "member";
  if (error.fields.email === "wrong") return "email";
  return "other";
}
