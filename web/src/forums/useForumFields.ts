import { useState } from "react";

import type { Channel } from "../servers/types.ts";
import { useSaveTags } from "./queries.ts";
import { anyTagChange, draftsOf, tagChanges, tagIssue } from "./tagDrafts.ts";

/** What the channel dialog edits of a forum: its tags, and whether a new post
 * needs one. A copy starts with those of its `source`. */
export function useForumFields(source: Channel | null, copied: boolean) {
  const [saved] = useState(() => source?.tags ?? []);
  const required = source?.require_tag === true;
  const [initial] = useState(() => draftsOf(saved, copied));
  const [tags, setTags] = useState(initial);
  const [requireTag, setRequireTag] = useState(required);
  const saveTags = useSaveTags();
  const changes = tagChanges(copied ? [] : saved, tags);
  return {
    tags,
    setTags,
    requireTag,
    setRequireTag,
    dirty:
      requireTag !== required ||
      (copied ? tags !== initial : anyTagChange(changes)),
    valid: tags.every((row) => tagIssue(tags, row) === null),
    save: (serverId: string, forumId: string) =>
      anyTagChange(changes)
        ? saveTags(serverId, forumId, changes)
        : Promise.resolve(),
  };
}

export type ForumFields = ReturnType<typeof useForumFields>;
