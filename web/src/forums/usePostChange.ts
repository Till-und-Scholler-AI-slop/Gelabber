import { useState } from "react";

import { ApiError } from "../api/client.ts";
import { confirmAction } from "../components/confirm.ts";
import { notifyError, useToasts } from "../components/toasts.ts";
import { translate } from "../i18n/catalog.ts";
import { forums } from "../i18n/catalogs/forums.ts";
import { usePostActions } from "./queries.ts";
import type { PostCard, PostPatch } from "./types.ts";
import { usePostTitle } from "./usePostTitle.ts";

/** The actions of a post's page: each says itself when it fails, and answers
 * whether it worked. A second click waits for the first. */
export function usePostChange(post: PostCard) {
  const actions = usePostActions(post);
  const title = usePostTitle()(post);
  const [busy, setBusy] = useState(false);
  const run = async (action: () => Promise<void>, failed: string) => {
    if (busy) return false;
    setBusy(true);
    try {
      await action();
      return true;
    } catch (error) {
      if (error instanceof ApiError && error.code === "pins_full")
        useToasts.getState().push("error", translate(forums, "error.pinsFull"));
      else notifyError(error, failed);
      return false;
    } finally {
      setBusy(false);
    }
  };
  const notSaved = () => translate(forums, "post.notSaved");
  return {
    change: (patch: PostPatch) => run(() => actions.change(patch), notSaved()),
    follow: (follow: boolean) => run(() => actions.follow(follow), notSaved()),
    /** Asks first. */
    remove: async () =>
      (await confirmAction({
        title: translate(forums, "post.deleteTitle"),
        message: translate(forums, "post.deleteText", { title }),
        confirmLabel: translate(forums, "post.delete"),
      })) && run(() => actions.remove(), translate(forums, "post.notDeleted")),
  };
}
