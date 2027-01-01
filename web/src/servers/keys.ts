/** The query keys of the servers. Not in `queries.ts`: that imports the unread
 * state, which needs them too. */
export const serverKeys = {
  all: (userId: string, generation: number) =>
    ["user", userId, generation, "servers"] as const,
  list: (userId: string, generation: number) =>
    ["user", userId, generation, "servers", "list"] as const,
  detail: (userId: string, generation: number, id: string) =>
    ["user", userId, generation, "servers", "detail", id] as const,
  /** The detail a channel is shown with until `detail` is there; without
   * `channelId`, that of every channel. */
  first: (userId: string, generation: number, id: string, channelId?: string) =>
    [
      "user",
      userId,
      generation,
      "servers",
      "first",
      id,
      ...(channelId === undefined ? [] : [channelId]),
    ] as const,
  /** Not under `servers`: a refresh of those need not ask again. */
  named: (userId: string, generation: number, id: string, text: string) =>
    ["user", userId, generation, "namedMembers", id, text] as const,
  invites: (userId: string, generation: number, id: string) =>
    ["user", userId, generation, "servers", "invites", id] as const,
  bans: (userId: string, generation: number, id: string) =>
    ["user", userId, generation, "servers", "bans", id] as const,
  memberJoins: (userId: string, generation: number, id: string) =>
    ["user", userId, generation, "servers", "memberJoins", id] as const,
  /** Without `id`: every server's, for a change that may touch them all. */
  safety: (userId: string, generation: number, id?: string) =>
    [
      "user",
      userId,
      generation,
      "servers",
      "safety",
      ...(id === undefined ? [] : [id]),
    ] as const,
  bots: (userId: string, generation: number, id: string) =>
    ["user", userId, generation, "servers", "bots", id] as const,
  webhooks: (userId: string, generation: number, id: string) =>
    ["user", userId, generation, "servers", "webhooks", id] as const,
  prunable: (userId: string, generation: number, id: string) =>
    ["user", userId, generation, "servers", "prunable", id] as const,
  /** Every filter of a server's audit log; the filter follows. */
  audit: (userId: string, generation: number, id: string) =>
    ["user", userId, generation, "servers", "audit", id] as const,
  template: (userId: string, generation: number, id: string) =>
    ["user", userId, generation, "servers", "template", id] as const,
  stats: (userId: string, generation: number, id: string) =>
    ["user", userId, generation, "servers", "stats", id] as const,
  /** Its entry in the directory, as its settings show it. */
  listingSettings: (userId: string, generation: number, id: string) =>
    ["user", userId, generation, "directory", "settings", id] as const,
  invitePreviews: (userId: string, generation: number) =>
    ["user", userId, generation, "invite"] as const,
  invite: (userId: string, generation: number, code: string) =>
    ["user", userId, generation, "invite", code] as const,
};
