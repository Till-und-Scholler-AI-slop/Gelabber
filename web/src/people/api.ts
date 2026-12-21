// Nicknames only the signed-in user sees (GEL-313), see
// `backend/api/src/nicknames.rs`.
import { api } from "../api/client.ts";

export type Nickname = { user_id: string; nickname: string };

/** The rows of `GET /api/me/nicknames` that are whole; anything else
 * counts as no nicknames. */
export function asNicknames(value: unknown): Nickname[] {
  if (!Array.isArray(value)) return [];
  return value.flatMap((row: unknown) => {
    if (typeof row !== "object" || row === null) return [];
    const { user_id, nickname } = row as Record<string, unknown>;
    return typeof user_id === "string" &&
      typeof nickname === "string" &&
      nickname !== ""
      ? [{ user_id, nickname }]
      : [];
  });
}

export const listNicknames = async (signal?: AbortSignal) =>
  asNicknames(await api<unknown>("/me/nicknames", { signal }));

export const setNickname = (userId: string, nickname: string) =>
  api<void>(`/users/${userId}/nickname`, {
    method: "PUT",
    body: { nickname },
  });

export const removeNickname = (userId: string) =>
  api<void>(`/users/${userId}/nickname`, { method: "DELETE" });
