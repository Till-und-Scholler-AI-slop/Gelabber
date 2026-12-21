import { api } from "../api/client.ts";
import type {
  Conversation,
  DirectMessage,
  Group,
  MessageRequest,
} from "./types.ts";

/** The signed-in user's DMs and groups, in the list's order. */
export const listDms = (signal?: AbortSignal) =>
  api<Conversation[]>("/dms", { signal });

export const getDm = (id: string, signal?: AbortSignal) =>
  api<Conversation>(`/dms/${id}`, { signal });

export const openDm = (userId: string) =>
  api<DirectMessage>("/dms", { method: "POST", body: { user_id: userId } });

/** Message requests to the signed-in user (#563). */
export const listRequests = (signal?: AbortSignal) =>
  api<MessageRequest[]>("/dms/requests", { signal });

export const acceptRequest = (id: string) =>
  api<DirectMessage>(`/dms/${id}/accept`, { method: "POST" });

export const declineRequest = (id: string) =>
  api<void>(`/dms/${id}/decline`, { method: "POST" });

/** Pins the conversation to the top of the signed-in user's list (GEL-282). */
export const pinDm = (id: string) =>
  api<Conversation>(`/dms/${id}/pin`, { method: "PUT" });

export const unpinDm = (id: string) =>
  api<Conversation>(`/dms/${id}/pin`, { method: "DELETE" });

/** Takes the DM out of the signed-in user's list and reads it; `openDm`
 *  brings it back (GEL-282). A group cannot be closed, only left. */
export const closeDm = (id: string) =>
  api<void>(`/dms/${id}/close`, { method: "POST" });

/** A group of the signed-in user and two to nine friends (GEL-311). */
export const createGroup = (userIds: readonly string[], name: string | null) =>
  api<Group>("/dms/groups", {
    method: "POST",
    body: { user_ids: userIds, name },
  });

/** Names the group, or with `null` takes its name away. */
export const renameGroup = (id: string, name: string | null) =>
  api<Group>(`/dms/${id}`, { method: "PATCH", body: { name } });

export const addGroupMembers = (id: string, userIds: readonly string[]) =>
  api<Group>(`/dms/${id}/members`, {
    method: "POST",
    body: { user_ids: userIds },
  });

/** The signed-in user leaves the group; the last one to leave ends it. */
export const leaveGroup = (id: string) =>
  api<void>(`/dms/${id}/members/me`, { method: "DELETE" });
