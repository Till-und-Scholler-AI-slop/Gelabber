// Who a new direct message can go to (#563): people already written to
// first, most recent first, then friends, then everyone else the user
// shares a server with, whose conversation starts as a message request.

import { matchScore } from "../components/quickSwitch.ts";
import type { FriendPerson } from "../friends/types.ts";
import type { ServerDetail } from "../servers/types.ts";
import type { Conversation } from "./types.ts";
import { compareNames } from "../i18n/format.ts";

export type DmCandidate = {
  id: string;
  name: string;
  /** Their username and their nicknames in the shared servers (GEL-91). */
  otherNames: string[];
  avatar_url: string | null;
  /** The shared servers, by name. */
  servers: string[];
  /** The conversation with them, when there is one. */
  dmId: string | null;
  /** A friend: the conversation opens as an ordinary DM. */
  friend: boolean;
};

export function dmCandidates(
  details: readonly ServerDetail[],
  dms: readonly Conversation[],
  me: string | undefined,
  friends: readonly FriendPerson[] = [],
): DmCandidate[] {
  const people = new Map<string, DmCandidate>();
  const add = (
    id: string,
    name: string,
    avatar_url: string | null,
  ): DmCandidate => {
    const known = people.get(id);
    if (known) return known;
    const person: DmCandidate = {
      id,
      name,
      otherNames: [],
      avatar_url,
      servers: [],
      dmId: null,
      friend: false,
    };
    people.set(id, person);
    return person;
  };
  for (const server of details)
    for (const member of server.members) {
      // A bot takes no direct message (GEL-292).
      if (member.user_id === me || member.bot) continue;
      const person = add(member.user_id, member.name, member.avatar_url);
      person.servers.push(server.name);
      person.otherNames.push(member.username);
      if (member.nickname) person.otherNames.push(member.nickname);
    }
  for (const friend of friends) {
    if (friend.id === me) continue;
    const person = add(friend.id, friend.name, friend.avatar_url);
    person.friend = true;
    person.otherNames.push(friend.username);
  }
  const recent: DmCandidate[] = [];
  for (const dm of dms) {
    // A group is no person to write to; a deleted account takes no new
    // message (GEL-291).
    if (dm.kind !== "dm" || dm.peer.deleted) continue;
    // An accepted DM stays open whatever the two share now.
    const person = add(dm.peer.id, dm.peer.name, dm.peer.avatar_url);
    person.dmId = dm.id;
    recent.push(person);
  }
  const rest = [...people.values()]
    .filter((person) => person.dmId === null)
    .sort(
      (a, b) =>
        Number(b.friend) - Number(a.friend) || compareNames(a.name, b.name),
    );
  return [...recent, ...rest];
}

/** The candidates whose name, or the viewer's nickname for them
 * (GEL-313), matches, best match first. */
export function filterCandidates(
  candidates: readonly DmCandidate[],
  query: string,
  nicknames: ReadonlyMap<string, string> = new Map(),
): DmCandidate[] {
  return candidates
    .flatMap((person, index) => {
      const scores = [person.name, nicknames.get(person.id)].flatMap((name) => {
        const score = name === undefined ? null : matchScore(query, name);
        return score === null ? [] : [score];
      });
      if (scores.length === 0) return [];
      return [{ person, score: Math.max(...scores), index }];
    })
    .sort((a, b) => b.score - a.score || a.index - b.index)
    .map(({ person }) => person);
}

/** The candidates called `name`, in whatever case. */
export function peopleNamed(
  candidates: readonly DmCandidate[],
  name: string,
): DmCandidate[] {
  const wanted = name.toLowerCase();
  return candidates.filter((person) => person.name.toLowerCase() === wanted);
}
