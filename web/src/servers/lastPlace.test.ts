import { describe, expect, it } from "vitest";

import { placeFromPath, startPlace, useLastPlace } from "./lastPlace.ts";

const servers = [{ id: "s1" }, { id: "s2" }];
const read = (rows: { id: string }[]) => ({ rows, settled: true });
const loading = { rows: undefined, settled: false };
const failed = { rows: undefined, settled: true };

describe("last place", () => {
  it("reads the place from workspace paths only", () => {
    expect(placeFromPath("/s/s2")).toEqual({ kind: "server", id: "s2" });
    expect(placeFromPath("/s/s2/c/c9")).toEqual({ kind: "server", id: "s2" });
    expect(placeFromPath("/d/d1")).toEqual({ kind: "dm", id: "d1" });
    expect(placeFromPath("/s/s2/settings")).toBeNull();
    expect(placeFromPath("/d")).toBeNull();
    expect(placeFromPath("/")).toBeNull();
    expect(placeFromPath("/invite/abc")).toBeNull();
  });

  it("reopens the remembered server while it is still listed", () => {
    const at = (id: string) => ({ kind: "server", id }) as const;
    expect(startPlace(at("s2"), read(servers), read([]))).toEqual(at("s2"));
    expect(startPlace(at("gone"), read(servers), read([]))).toEqual(at("s1"));
    expect(startPlace(undefined, read(servers), loading)).toEqual(at("s1"));
  });

  it("waits for the DM list before giving up on a remembered DM", () => {
    const dm = { kind: "dm", id: "d1" } as const;
    const first = { kind: "server", id: "s1" };
    expect(startPlace(dm, read(servers), loading)).toBeUndefined();
    expect(startPlace(dm, read(servers), read([{ id: "d1" }]))).toEqual(dm);
    expect(startPlace(dm, read(servers), read([]))).toEqual(first);
    expect(startPlace(dm, read([]), failed)).toBeNull();
  });

  it("waits for the servers and has nowhere to go without any", () => {
    expect(startPlace(undefined, loading, read([]))).toBeUndefined();
    expect(startPlace(undefined, read([]), read([]))).toBeNull();
  });

  // GEL-339: what the device kept leaves rows out.
  it("gives up on no place because a saved list lacks it", () => {
    const saved = (rows: { id: string }[]) => ({ rows, settled: false });
    const dm = { kind: "dm", id: "d1" } as const;
    const server = { kind: "server", id: "s3" } as const;
    expect(startPlace(dm, saved(servers), saved([]))).toBeUndefined();
    expect(startPlace(dm, saved(servers), saved([{ id: "d1" }]))).toEqual(dm);
    expect(startPlace(server, saved(servers), read([]))).toBeUndefined();
    expect(startPlace(undefined, saved([]), read([]))).toBeUndefined();
  });

  it("keeps one place per account", () => {
    const { remember } = useLastPlace.getState();
    remember("u1", { kind: "server", id: "s1" });
    remember("u2", { kind: "dm", id: "d1" });
    const before = useLastPlace.getState().byUser;
    remember("u1", { kind: "server", id: "s1" });
    expect(useLastPlace.getState().byUser).toBe(before);
    expect(before).toEqual({
      u1: { kind: "server", id: "s1" },
      u2: { kind: "dm", id: "d1" },
    });
  });
});
