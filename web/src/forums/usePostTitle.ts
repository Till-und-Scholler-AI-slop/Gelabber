import { useT } from "../i18n/catalog.ts";
import { forums } from "../i18n/catalogs/forums.ts";
import { useShownPerson } from "../people/shownPerson.ts";
import type { PostCard } from "./types.ts";

/** The title of a post, or whose it is where a media channel's has none. */
export function usePostTitle(): (post: PostCard) => string {
  const t = useT(forums);
  const shown = useShownPerson();
  return (post) =>
    post.title || t("post.untitled", { name: shown(post.author).name });
}
