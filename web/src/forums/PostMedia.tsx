import { useState } from "react";

import { useUserId } from "../auth/scope.ts";
import { LargeAttachment } from "../components/Attachments.tsx";
import { useCovers } from "../components/fileFace.ts";
import { ArrowRightIcon } from "../components/Icons.tsx";
import { OpenViewer, type Viewed } from "../components/openViewer.ts";
import { IconButton } from "../components/ui/IconButton.tsx";
import { Viewer } from "../components/Viewer.tsx";
import { useT } from "../i18n/catalog.ts";
import { forums } from "../i18n/catalogs/forums.ts";
import type { PostCard } from "./types.ts";

/** The files a post of a media channel is about (GEL-276), one at a time,
 * above its replies. */
export function PostMedia({ post }: { post: PostCard }) {
  const t = useT(forums);
  const me = useUserId();
  const covers = useCovers();
  const [chosen, setChosen] = useState<string>();
  const [viewed, setViewed] = useState<Viewed | null>(null);
  const files = post.media ?? [];
  const at = Math.max(
    0,
    files.findIndex((file) => file.id === chosen),
  );
  const file = files[at];
  if (!file) return null;
  const go = (step: number) =>
    setChosen(files[(at + step + files.length) % files.length]!.id);
  return (
    <section className="post-media" aria-label={t("post.media")}>
      <OpenViewer.Provider value={setViewed}>
        <LargeAttachment
          key={file.id}
          attachment={file}
          among={files}
          {...covers}
          editAlt={
            post.author.id === me && post.first_message_id
              ? { messageId: post.first_message_id, channelId: post.id }
              : undefined
          }
        />
      </OpenViewer.Provider>
      {files.length > 1 ? (
        <div className="post-media__steps">
          <IconButton
            size="sm"
            label={t("post.previousFile")}
            icon={<ArrowRightIcon size={18} className="rotate-180" />}
            onClick={() => go(-1)}
          />
          <span role="status">
            {t("post.fileOf", { n: at + 1, total: files.length })}
          </span>
          <IconButton
            size="sm"
            label={t("post.nextFile")}
            icon={<ArrowRightIcon size={18} />}
            onClick={() => go(1)}
          />
        </div>
      ) : null}
      <Viewer viewed={viewed} onClose={() => setViewed(null)} />
    </section>
  );
}
