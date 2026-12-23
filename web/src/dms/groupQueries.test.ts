// GEL-311: the gateway's `group` frame reads the group again. One the
// viewer is still in shows its change; one that answers 404 leaves the
// list, and the view when it is on screen.
import { QueryClient } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ApiError } from "../api/client.ts";
import { takeStamp, type ScopeStamp } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import type { Conversation, Group } from "./types.ts";

const server = vi.hoisted(() => ({
  getDm: (): Promise<unknown> => Promise.reject(new Error("unset")),
}));
vi.mock("./api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api.ts")>()),
  getDm: () => server.getDm(),
}));

import { applyGroupFrame } from "./groupQueries.ts";
import { useLastDm } from "./lastDm.ts";
import { dmKeys } from "./queries.ts";

const USER = "u-lena";
const member = (id: string, name: string) => ({
  id,
  name,
  avatar_url: null,
  joined_at: "2026-12-20T00:00:00Z",
});
const group = (id: string, name?: string): Group => ({
  id,
  kind: "group",
  callable: true,
  created_at: "2026-12-20T00:00:00Z",
  members: [
    member(USER, "Lena"),
    member("u-anna", "Anna"),
    member("u-ben", "Ben"),
  ],
  ...(name ? { name } : {}),
});

let client: QueryClient;
let stamp: ScopeStamp;
const list = () => dmKeys.list(stamp.userId, stamp.generation);
const rows = () => client.getQueryData<Conversation[]>(list());
const view = (viewing: boolean) => {
  const leave = vi.fn(() => Promise.resolve());
  return { leave, view: { viewing: () => viewing, leave } };
};

beforeEach(() => {
  useSession.setState({
    status: "authenticated",
    user: { id: USER, name: "Lena" } as never,
  });
  stamp = takeStamp()!;
  client = new QueryClient();
  client.setQueryData<Conversation[]>(list(), [group("g1"), group("g2")]);
});
afterEach(() => useSession.setState({ status: "unknown", user: null }));

describe("the group frame", () => {
  it("shows a renamed group's new name in the list", async () => {
    server.getDm = () => Promise.resolve(group("g2", "Wanderfreunde"));
    const { leave, view: shown } = view(true);
    await applyGroupFrame(client, stamp, "g2", shown);
    expect(rows()?.find((row) => row.id === "g2")).toMatchObject({
      name: "Wanderfreunde",
    });
    expect(leave).not.toHaveBeenCalled();
  });

  it("lists a group the viewer was just added to", async () => {
    server.getDm = () => Promise.resolve(group("g3", "Neu"));
    await applyGroupFrame(client, stamp, "g3", view(false).view);
    expect(rows()?.map((row) => row.id)).toContain("g3");
  });

  it("drops a group that answers 404 and leaves it when it is open", async () => {
    server.getDm = () =>
      Promise.reject(new ApiError("not_found", 404, "Not found."));
    useLastDm.getState().remember(USER, "g1");
    const { leave, view: open } = view(true);
    await applyGroupFrame(client, stamp, "g1", open);
    expect(rows()?.map((row) => row.id)).toEqual(["g2"]);
    expect(leave).toHaveBeenCalledOnce();
    expect(useLastDm.getState().byUser[USER]).toBeUndefined();
  });

  it("drops one that is not open without leaving the view", async () => {
    server.getDm = () =>
      Promise.reject(new ApiError("not_found", 404, "Not found."));
    const { leave, view: elsewhere } = view(false);
    await applyGroupFrame(client, stamp, "g1", elsewhere);
    expect(rows()?.map((row) => row.id)).toEqual(["g2"]);
    expect(leave).not.toHaveBeenCalled();
  });

  it("keeps the group when the read fails for another reason", async () => {
    server.getDm = () => Promise.reject(new ApiError("network", 0, "Down."));
    await applyGroupFrame(client, stamp, "g1", view(true).view);
    expect(rows()?.map((row) => row.id)).toEqual(["g1", "g2"]);
  });
});
