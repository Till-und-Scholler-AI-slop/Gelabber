import { api } from "../api/client.ts";
import type { DirectMessage, MessageRequest } from "./types.ts";

export const listDms = (signal?: AbortSignal) =>
  api<DirectMessage[]>("/dms", { signal });

export const getDm = (id: string, signal?: AbortSignal) =>
  api<DirectMessage>(`/dms/${id}`, { signal });

export const openDm = (userId: string) =>
  api<DirectMessage>("/dms", { method: "POST", body: { user_id: userId } });

/** Message requests to the signed-in user (#563). */
export const listRequests = (signal?: AbortSignal) =>
  api<MessageRequest[]>("/dms/requests", { signal });

export const acceptRequest = (id: string) =>
  api<DirectMessage>(`/dms/${id}/accept`, { method: "POST" });

export const declineRequest = (id: string) =>
  api<void>(`/dms/${id}/decline`, { method: "POST" });

/** Pins the DM to the top of the signed-in user's list (GEL-282). */
export const pinDm = (id: string) =>
  api<DirectMessage>(`/dms/${id}/pin`, { method: "PUT" });

export const unpinDm = (id: string) =>
  api<DirectMessage>(`/dms/${id}/pin`, { method: "DELETE" });

/** Takes the DM out of the signed-in user's list and reads it; `openDm`
 *  brings it back (GEL-282). */
export const closeDm = (id: string) =>
  api<void>(`/dms/${id}/close`, { method: "POST" });
