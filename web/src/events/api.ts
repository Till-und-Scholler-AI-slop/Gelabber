// What a server plans in one of its voice channels and who is going
// (GEL-280, protocol-rest-auth §4.9). An event is known to whoever sees its
// voice channel; one that is over is gone.

import { ApiError, api } from "../api/client.ts";
import {
  count,
  flag,
  listOf,
  record,
  text,
  textOrNull,
  type Check,
} from "../api/shapes.ts";
import { malformed, whole, wholeRows } from "../api/wire.ts";

export const EVENT_TITLE_MAX = 100;
export const EVENT_DESCRIPTION_MAX = 1000;
/** How long an event without an end lasts, as `OPEN_END` in
 * backend/api/src/servers/events.rs. */
export const OPEN_END_MS = 2 * 60 * 60_000;

export type EventPerson = {
  id: string;
  name: string;
  avatar_url: string | null;
};

export type ServerEvent = {
  id: string;
  server_id: string;
  channel_id: string;
  title: string;
  /** "" without one. */
  description: string;
  starts_at: string;
  ends_at: string | null;
  /** `null` once that account is deleted. */
  creator: EventPerson | null;
  /** The account may change and cancel it. */
  editable: boolean;
  going: boolean;
  going_count: number;
  /** The first few people going. */
  people: EventPerson[];
};

/** What the dialog sends: the whole event. */
export type EventPlan = Pick<
  ServerEvent,
  "title" | "description" | "channel_id" | "starts_at" | "ends_at"
>;

const isPerson = (value: unknown): boolean =>
  record(value) &&
  text(value.id) &&
  text(value.name) &&
  textOrNull(value.avatar_url);

const isEvent: Check<ServerEvent> = (value): value is ServerEvent =>
  record(value) &&
  text(value.id) &&
  text(value.server_id) &&
  text(value.channel_id) &&
  text(value.title) &&
  text(value.description) &&
  text(value.starts_at) &&
  textOrNull(value.ends_at) &&
  (value.creator === null || isPerson(value.creator)) &&
  flag(value.editable) &&
  flag(value.going) &&
  count(value.going_count) &&
  listOf(value.people, isPerson);

const one = (value: unknown) => whole(value, isEvent, "event");

/** The server's events by start; `null` from a v0.31 server, which has none
 * (remove in v0.33). */
export async function listEvents(
  serverId: string,
  signal?: AbortSignal,
): Promise<ServerEvent[] | null> {
  try {
    const answer = await api<unknown>(`/servers/${serverId}/events`, {
      signal,
    });
    if (!record(answer)) throw malformed("event list", answer);
    return wholeRows(answer.events, isEvent, "event");
  } catch (error) {
    if (error instanceof ApiError && error.status === 404) return null;
    throw error;
  }
}

export const createEvent = (serverId: string, plan: EventPlan) =>
  api<unknown>(`/servers/${serverId}/events`, {
    method: "POST",
    body: plan,
  }).then(one);

export const updateEvent = (eventId: string, plan: EventPlan) =>
  api<unknown>(`/events/${eventId}`, { method: "PUT", body: plan }).then(one);

/** Cancels it: it is gone, and those going hear of it. */
export const cancelEvent = (eventId: string) =>
  api<null>(`/events/${eventId}`, { method: "DELETE" });

export const setGoing = (eventId: string, going: boolean) =>
  api<unknown>(`/events/${eventId}/going`, {
    method: going ? "PUT" : "DELETE",
  }).then(one);
