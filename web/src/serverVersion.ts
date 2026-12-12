// The server's version and what this tab makes of it (GEL-283). The server
// names it in every session answer (`server_version`) and in each gateway
// `ok` frame (`v`), so a tab that outlived an upgrade learns of it when its
// socket comes back. A server from before v0.15 names none: nothing shows.

import { create } from "zustand";

import { APP_VERSION } from "./version.ts";

/**
 * What a tab of version `own` shows against a server of version `server`:
 * - `null`: the same version, or no version to compare;
 * - `"reload"`: another version; reloading loads the server's own client;
 * - `"unsupported"`: older than the server's previous minor version, which
 *   the server no longer supports (AGENTS.md, "Judgment").
 */
export type VersionNotice = "reload" | "unsupported" | null;

type Minor = readonly [major: number, minor: number];

/** `major.minor` of a version such as `0.15.2` or `v0.15.0-rc.1`. */
export function minorOf(version: string): Minor | null {
  const match = /^v?(\d+)\.(\d+)(?:\D|$)/.exec(version.trim());
  return match ? [Number(match[1]), Number(match[2])] : null;
}

function normalized(version: string): string {
  return version.trim().replace(/^v/, "");
}

export function versionNotice(
  own: string,
  server: string | null,
): VersionNotice {
  if (!server) return null;
  const mine = minorOf(own);
  const theirs = minorOf(server);
  if (!mine || !theirs) return null;
  if (normalized(own) === normalized(server)) return null;
  const [major, minor] = theirs;
  const older = mine[0] < major || (mine[0] === major && mine[1] < minor - 1);
  return older ? "unsupported" : "reload";
}

export const useServerVersion = create<{ server: string | null }>(() => ({
  server: null,
}));

/** Takes `server_version` or `v` as the server sent it, if it sent one. */
export function reportServerVersion(value: unknown): void {
  if (typeof value !== "string" || !value.trim()) return;
  if (useServerVersion.getState().server === value) return;
  useServerVersion.setState({ server: value });
}

/** Whether the server named a version of `major.minor` or later; false
 *  while it named none, or one this tab cannot read. */
export function serverAtLeast(major: number, minor: number): boolean {
  const server = useServerVersion.getState().server;
  const theirs = server ? minorOf(server) : null;
  return (
    theirs !== null &&
    (theirs[0] > major || (theirs[0] === major && theirs[1] >= minor))
  );
}

/** From v0.18 the server answers a send whose nonce it saved already with
 *  that message instead of saving it twice (GEL-306): a send whose answer
 *  got lost may go again. Servers before v0.18 do not (remove in v0.19). */
export function serverDedupesSends(): boolean {
  return serverAtLeast(0, 18);
}

/** This tab's notice, for components. */
export function useVersionNotice(): VersionNotice {
  return useServerVersion((state) => versionNotice(APP_VERSION, state.server));
}
