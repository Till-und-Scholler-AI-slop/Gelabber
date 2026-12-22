// Whose names and pictures apply where a person shows (GEL-91, GEL-94): a
// server's pages provide what its members show there (`InServer`), and
// everything inside shows people through `useShownPerson`. Outside them (DMs,
// groups, friends, the inbox) everyone shows as their account.

import { createContext, useCallback, useContext } from "react";

import {
  shownPerson,
  type NamedPerson,
  type ServerLooks,
  type ShownPerson,
} from "./displayName.ts";
import { useNicknames } from "./nicknames.ts";

export const ServerPeople = createContext<ServerLooks>(null);

/** Whether the people here show as in a server. */
export function useInServer(): boolean {
  return useContext(ServerPeople) !== null;
}

/** `shownPerson` with the viewer's nicknames and the server around. */
export function useShownPerson(): (
  person: NamedPerson & { avatar_url?: string | null },
) => ShownPerson {
  const nicknames = useNicknames();
  const server = useContext(ServerPeople);
  return useCallback(
    (person) => shownPerson(person, nicknames, server),
    [nicknames, server],
  );
}
