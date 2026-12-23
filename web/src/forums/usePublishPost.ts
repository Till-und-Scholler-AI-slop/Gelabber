import { useEffect, useRef, useState } from "react";

import { useUserId } from "../auth/scope.ts";
import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { randomUuid } from "../lib/uuid.ts";
import { notifyDroppedMentions } from "../messages/droppedMentions.ts";
import {
  altTextsById,
  forgetUploads,
  rejectedUploads,
  spoilersById,
  uploadFile,
} from "../messages/uploads.ts";
import { useCreatePost } from "./queries.ts";
import type { NewPost, PostCard } from "./types.ts";

type Written = Pick<NewPost, "title" | "content" | "tag_ids">;

type Outcome =
  | { state: "done"; post: PostCard }
  /** The server turned files down; they go up again on the next try. */
  | { state: "refused"; reasons: string[] }
  /** The dialog is gone. */
  | { state: "stopped" };

/** Uploads the files of a post and publishes it; rejects as the server refused
 * it. The same post sent again after a lost answer is not made twice. */
export function usePublishPost(serverId: string, forumId: string) {
  const userId = useUserId();
  const create = useCreatePost(serverId, forumId);
  /** How much of the files is up, in percent; `null` while nothing is sent. */
  const [percent, setPercent] = useState<number | null>(null);
  const attempt = useRef({ of: "", nonce: "" });
  const running = useRef<AbortController | null>(null);
  useEffect(() => () => running.current?.abort(), []);

  const send = async (
    post: Written,
    files: readonly File[],
    signal: AbortSignal,
  ): Promise<Outcome> => {
    const total = files.reduce((sum, file) => sum + file.size, 0) || 1;
    let before = 0;
    const ids: string[] = [];
    for (const file of files) {
      const at = (share: number) =>
        setPercent(Math.floor(((before + file.size * share) / total) * 100));
      ids.push(
        await uploadFile(forumId, file, {
          userId,
          signal,
          check: () => signal.throwIfAborted(),
          onStage: () => {},
          onPercent: (part) => at(part / 100),
        }),
      );
      before += file.size;
      at(0);
    }
    const input = {
      ...post,
      attachment_ids: ids,
      attachment_descriptions: altTextsById(files, ids),
      attachment_spoilers: spoilersById(files, ids),
    };
    const of = JSON.stringify(input);
    if (attempt.current.of !== of)
      attempt.current = { of, nonce: randomUuid() };
    const created = await create({ ...input, nonce: attempt.current.nonce });
    forgetUploads(files);
    notifyDroppedMentions(created);
    return signal.aborted
      ? { state: "stopped" }
      : { state: "done", post: created.post };
  };

  return {
    percent,
    publish: async (
      post: Written,
      files: readonly File[],
    ): Promise<Outcome> => {
      const controller = new AbortController();
      running.current = controller;
      setPercent(0);
      try {
        return await send(post, files, controller.signal);
      } catch (error) {
        if (controller.signal.aborted) return { state: "stopped" };
        const reasons = rejectedUploads(error, files);
        if (reasons)
          return {
            state: "refused",
            // Without a file's name: the uploads are gone, or not what was
            // announced.
            reasons: reasons.length
              ? reasons
              : [translate(chat, "send.uploadFailed")],
          };
        throw error;
      } finally {
        setPercent(null);
      }
    },
  };
}
