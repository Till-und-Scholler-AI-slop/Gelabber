// Whose names apply where a person shows (GEL-91): a server's pages
// provide its members' nicknames (`InServer`), and everything inside shows
// people through `useShownPerson`. Outside them (DMs, groups, friends, the inbox)
// no server's nicknames apply.

import { createContext, useCallback, useContext } from "react";

import {
  shownPerson,
  type NamedPerson,
  type ServerNicknames,
  type ShownPerson,
} from "./displayName.ts";
import { useNicknames } from "./nicknames.ts";

export const ServerNames = createContext<ServerNicknames>(null);

/** Whether the names here are a server's. */
export function useInServer(): boolean {
  return useContext(ServerNames) !== null;
}

/** `shownPerson` with the viewer's nicknames and the server's around. */
export function useShownPerson(): (
  person: NamedPerson & { avatar_url?: string | null },
) => ShownPerson {
  const nicknames = useNicknames();
  const server = useContext(ServerNames);
  return useCallback(
    (person) => shownPerson(person, nicknames, server),
    [nicknames, server],
  );
}
