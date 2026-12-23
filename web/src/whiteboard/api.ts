// The routes of a server's whiteboard (docs/native/protocol-rest-auth.md §4.9).

import { api } from "../api/client.ts";
import { malformed } from "../api/wire.ts";
import {
  parseElement,
  parsePage,
  type BoardElement,
  type BoardPage,
  type Shape,
} from "./elements.ts";

const board = (serverId: string) => `/servers/${serverId}/whiteboard`;

export async function readBoard(
  serverId: string,
  since: number,
  signal: AbortSignal,
): Promise<BoardPage> {
  const answer = await api<unknown>(`${board(serverId)}?since=${since}`, {
    signal,
  });
  const page = parsePage(answer);
  if (!page) throw malformed("whiteboard", answer);
  return page;
}

/** `PUT` puts a new element or one that was removed on the board, `PATCH`
 * changes one that is there. */
export async function writeElement(
  serverId: string,
  id: string,
  method: "PUT" | "PATCH",
  shape: Shape,
): Promise<BoardElement> {
  const answer = await api<unknown>(`${board(serverId)}/elements/${id}`, {
    method,
    body: shape,
  });
  const element = parseElement(answer);
  if (!element) throw malformed("whiteboard element", answer);
  return element;
}

export const removeElement = (serverId: string, id: string) =>
  api<null>(`${board(serverId)}/elements/${id}`, { method: "DELETE" });

export const clearBoard = (serverId: string) =>
  api<null>(board(serverId), { method: "DELETE" });
