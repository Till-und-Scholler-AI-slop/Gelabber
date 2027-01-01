import type { ReadState } from "./readState.ts";

/** For tests: channel c1 of server s1, read to its end. As the answer to
 * "mark as read" anything else puts a notice over the chat, 600 ms after the
 * pane opened, which moves what a test clicks and hides a message's buttons
 * (GEL-681). */
export const fakeRead = (patch: Partial<ReadState> = {}): ReadState => ({
  channel_id: "c1",
  server_id: "s1",
  read_message_id: "m1",
  read_at: "2026-11-27T08:00:00Z",
  read_order: 1,
  membership_at: "2026-11-01T00:00:00Z",
  latest_order: 1,
  unread_count: 0,
  mention_count: 0,
  suppress_everyone: false,
  content_hidden: false,
  ...patch,
});
