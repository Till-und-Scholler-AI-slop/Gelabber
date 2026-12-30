import { useLayoutEffect, useRef, useState } from "react";

import { ChannelTopicDetails } from "../components/ChannelTopic.tsx";
import { PlusIcon } from "../components/Icons.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { useMinute } from "../lib/useMinute.ts";
import { Button } from "../components/ui/Button.tsx";
import { MenuChoice } from "../components/MenuChoice.tsx";
import { SkeletonRows } from "../components/ui/Skeleton.tsx";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { forums } from "../i18n/catalogs/forums.ts";
import { useReadState } from "../messages/readState.ts";
import { ModeratesHere } from "../messages/spoilers.ts";
import { can } from "../servers/permissions.ts";
import type { Channel, ServerDetail } from "../servers/types.ts";
import { useWriting } from "../servers/useWriting.ts";
import { ForumCard } from "./ForumCard.tsx";
import { NewPostDialog } from "./NewPostDialog.tsx";
import { MediaGrid } from "./MediaGrid.tsx";
import { listedPosts } from "./pages.ts";
import { useForumPosts } from "./queries.ts";
import {
  choosePostTags,
  listPlaces,
  rememberPostSort,
  usePostFilter,
  usePostSort,
} from "./sort.ts";
import { TagToggles } from "./TagChips.tsx";
import type { ForumTag, PostCard } from "./types.ts";

const NO_TAGS: readonly ForumTag[] = [];

/** The posts of a forum, sorted and filtered, and "Neuer Beitrag". */
export function ForumList({
  server,
  forum,
}: {
  server: ServerDetail;
  forum: Channel;
}) {
  const t = useT(forums);
  const tChat = useT(chat);
  const sort = usePostSort();
  const tags = forum.tags ?? NO_TAGS;
  const chosen = usePostFilter(forum.id);
  // A tag deleted since it was chosen filters nothing.
  const filter = tags
    .filter((tag) => chosen.includes(tag.id))
    .map((tag) => tag.id);
  const gallery = forum.kind === "media";
  const query = useForumPosts(forum.id, {
    sort,
    tags: filter,
    ...(gallery && { gallery }),
  });
  const { pinned, posts } = listedPosts(query.data?.pages ?? []);
  const listed = [...pinned, ...posts];
  /** Nothing to sort or filter yet: the page only offers the first post. */
  const empty = query.isSuccess && listed.length === 0 && filter.length === 0;
  const rows = useReadState().data;
  const now = useMinute(true);
  const [writing, setWriting] = useState(false);
  const scroller = useRef<HTMLDivElement>(null);
  // The posts loaded before are there at once: back from a post, the list
  // stands where it was left.
  useLayoutEffect(() => {
    const list = scroller.current;
    if (!list) return;
    list.scrollTop = listPlaces.get(forum.id) ?? 0;
    return () => void listPlaces.set(forum.id, list.scrollTop);
  }, [forum.id]);
  const { canWrite, readOnlyNote } = useWriting(server, forum);
  const mayPost = canWrite && (!gallery || can(server, "send_files"));
  const unread = (post: PostCard) =>
    rows
      ? (rows.find((row) => row.channel_id === post.id)?.mention_count ?? 0)
      : post.unread_count;
  const create = (
    <Button
      variant="primary"
      icon={<PlusIcon size={16} />}
      disabled={!mayPost}
      onClick={() => setWriting(true)}
    >
      {t("list.new")}
    </Button>
  );
  return (
    <div ref={scroller} className={`forum-list${gallery ? " is-gallery" : ""}`}>
      <div className="forum-list__column">
        {empty ? null : (
          <div className="forum-list__tools">
            {create}
            {tags.length > 0 ? (
              <TagToggles
                tags={tags}
                ids={filter}
                onChange={(ids) => choosePostTags(forum.id, ids)}
                label={t("list.tags")}
              />
            ) : null}
            <MenuChoice
              label={t("list.sort")}
              options={[
                { value: "activity", label: t("list.sortActivity") },
                { value: "newest", label: t("list.sortNewest") },
              ]}
              value={sort}
              onChange={rememberPostSort}
            />
          </div>
        )}
        {mayPost ? null : (
          <p className="ui-hint">
            {canWrite
              ? t("list.noFiles")
              : (readOnlyNote ?? tChat("composer.readOnly"))}
          </p>
        )}
        {query.isPending ? (
          <SkeletonRows count={4} avatars />
        ) : query.isError && !query.data ? (
          <LoadError
            message={t("list.failed")}
            pending={query.isFetching}
            onRetry={() => void query.refetch()}
          />
        ) : listed.length === 0 ? (
          <div className="forum-list__empty">
            <h2>
              {t(filter.length > 0 ? "list.emptyFiltered" : "list.empty")}
            </h2>
            {filter.length > 0 ? null : (
              <>
                {forum.topic ? (
                  <ChannelTopicDetails topic={forum.topic} guideline />
                ) : null}
                {create}
              </>
            )}
          </div>
        ) : gallery ? (
          <ModeratesHere.Provider value={can(server, "manage_messages")}>
            <MediaGrid
              posts={listed}
              unread={unread}
              covered={forum.content_warning === "spoiler"}
            />
          </ModeratesHere.Provider>
        ) : (
          <ul className="forum-list__posts" aria-label={t("list.posts")}>
            {listed.map((post) => (
              <li key={post.id}>
                <ForumCard
                  post={post}
                  tags={tags}
                  unread={unread(post)}
                  now={now}
                />
              </li>
            ))}
          </ul>
        )}
        {query.isFetchNextPageError ? (
          <p role="alert" className="ui-field-error">
            {t("list.failed")}
          </p>
        ) : null}
        {query.hasNextPage ? (
          <Button
            className="forum-list__more"
            pending={query.isFetchingNextPage}
            pendingLabel={t("list.loadingMore")}
            onClick={() => void query.fetchNextPage()}
          >
            {t("list.more")}
          </Button>
        ) : null}
      </div>
      <NewPostDialog
        forum={forum}
        server={server}
        open={writing}
        onClose={() => setWriting(false)}
      />
    </div>
  );
}
