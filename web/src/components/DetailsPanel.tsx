// What a conversation shared, over its history (GEL-148): pictures and
// videos, other files, links, and the pin list of GEL-116.

import {
  useContext,
  useEffect,
  useId,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { BlockedFold } from "../blocks/BlockedFold.tsx";
import { useBlockedRuns } from "../blocks/useBlockedRuns.ts";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import {
  attachmentDownloadUrl,
  attachmentUrl,
  thumbnailUrl,
} from "../messages/api.ts";
import { confirmLeaving } from "../messages/externalLinks.tsx";
import { PinList, type PinListProps } from "../messages/PinnedMessages.tsx";
import { isVideoType } from "../messages/rules.ts";
import {
  useShared,
  type SharedAttachment,
  type SharedKind,
  type SharedLink,
  type SharedLists,
} from "../messages/sharedLists.ts";
import { useSpoilersShown } from "../messages/spoilers.ts";
import { BotLabel } from "./BotLabel.tsx";
import { OtherFiles } from "./Attachments.tsx";
import { useDownload } from "./download.ts";
import { playable, useCovers } from "./fileFace.ts";
import { BackIcon, ChatIcon, FileIcon, PlayIcon } from "./Icons.tsx";
import { lightboxImage } from "./lightboxImage.ts";
import { formatFull, formatWhen } from "./messageTime.ts";
import { OpenViewer } from "./openViewer.ts";
import { personName } from "./personName.ts";
import { SpoilerCover } from "./SpoilerCover.tsx";
import { Button } from "./ui/Button.tsx";
import { nextChipIndex } from "./ui/chipKeys.ts";
import { IconButton } from "./ui/IconButton.tsx";
import "./details.css";

const TABS = ["media", "files", "links", "pins"] as const;
export type DetailsTab = (typeof TABS)[number];

export function DetailsPanel({
  about,
  tab,
  onTab,
  onClose,
  ...pins
}: PinListProps & {
  /** What the conversation is about, over the lists. */
  about?: ReactNode;
  tab: DetailsTab;
  onTab: (tab: DetailsTab) => void;
  onClose: () => void;
}) {
  const t = useT(chat);
  const id = useId();
  const selected = useRef<HTMLButtonElement>(null);
  // On a phone the panel hides the header with what opened it.
  useEffect(() => selected.current?.focus({ preventScroll: true }), []);
  const { channelId, fold, onJump } = pins;
  const list = { channelId, fold, onJump };
  return (
    <section className="lr-search" aria-label={t("details.title")}>
      <div className="lr-details-head">
        <div
          role="tablist"
          aria-label={t("details.title")}
          className="lr-details-tabs"
        >
          {TABS.map((name, index) => (
            <button
              key={name}
              ref={name === tab ? selected : undefined}
              type="button"
              role="tab"
              id={`${id}-${name}`}
              aria-controls={`${id}-panel`}
              aria-selected={name === tab}
              tabIndex={name === tab ? 0 : -1}
              className="lr-details-tab"
              onClick={() => onTab(name)}
              onKeyDown={(event) => {
                const next = nextChipIndex(
                  event.key,
                  index,
                  TABS.map(() => false),
                );
                if (next === null) return;
                event.preventDefault();
                onTab(TABS[next]!);
                const sibling =
                  event.currentTarget.parentElement?.children[next];
                if (sibling instanceof HTMLElement) sibling.focus();
              }}
            >
              {t(`details.${name}`)}
            </button>
          ))}
        </div>
        <button
          type="button"
          onClick={onClose}
          className="lr-search-close"
          aria-label={t("pane.backToChat")}
        >
          <BackIcon size={20} />
          <span>{t("pane.backToChat")}</span>
        </button>
      </div>
      {about}
      <div
        role="tabpanel"
        id={`${id}-panel`}
        aria-labelledby={`${id}-${tab}`}
        className="lr-details-panel"
      >
        {tab === "media" ? <Media {...list} /> : null}
        {tab === "files" ? <Files {...list} /> : null}
        {tab === "links" ? <Links {...list} /> : null}
        {tab === "pins" ? <PinList {...pins} /> : null}
      </div>
    </section>
  );
}

type ListProps = Pick<PinListProps, "channelId" | "fold" | "onJump">;

const NONE = {
  media: "details.noMedia",
  files: "details.noFiles",
  links: "details.noLinks",
} as const;

/** One list, read on as its end comes near. */
function SharedList<K extends SharedKind>({
  channelId,
  kind,
  fold,
  children,
}: {
  channelId: string;
  kind: K;
  fold: boolean;
  children: (row: SharedLists[K], rows: readonly SharedLists[K][]) => ReactNode;
}) {
  const t = useT(chat);
  const query = useShared(channelId, kind);
  const pages = query.data?.pages;
  const rows = pages?.flatMap((page) => page.rows) ?? [];
  const runs = useBlockedRuns(rows, fold);
  const [unfolded, setUnfolded] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
  const scroller = useRef<HTMLDivElement>(null);
  const end = useRef<HTMLDivElement>(null);
  const { fetchNextPage, isFetchNextPageError } = query;
  const readsOn =
    query.hasNextPage && !query.isFetching && !isFetchNextPageError;
  // Observed anew after each page: one that left the end in view, also one
  // without rows, is followed by the next.
  useEffect(() => {
    if (!readsOn || !end.current) return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) void fetchNextPage();
      },
      { root: scroller.current, rootMargin: "0px 0px 600px" },
    );
    observer.observe(end.current);
    return () => observer.disconnect();
  }, [readsOn, fetchNextPage]);
  const failed = isFetchNextPageError || (query.isError && !query.data);
  return (
    <div
      ref={scroller}
      className="lr-search-results"
      aria-busy={query.isFetching || undefined}
    >
      <ul className={`lr-details-list is-${kind}`}>
        {rows.map((row, index) => {
          const key = rowKey(row);
          const start = runs?.start[index] ?? -1;
          if (start === -1 || unfolded.has(rowKey(rows[start]!)))
            return <li key={key}>{children(row, rows)}</li>;
          if (start !== index) return null;
          const run = rows.slice(start, start + (runs?.length.get(start) ?? 1));
          return (
            <li key={key} className="is-fold">
              <BlockedFold
                count={new Set(run.map((entry) => entry.message_id)).size}
                onShow={() => setUnfolded((shown) => new Set(shown).add(key))}
              />
            </li>
          );
        })}
      </ul>
      {query.data && !query.hasNextPage && rows.length === 0 ? (
        <p>{t(NONE[kind as SharedKind])}</p>
      ) : null}
      {query.isPending || query.isFetchingNextPage ? (
        <p>{t("details.loading")}</p>
      ) : null}
      {failed ? (
        <div role="alert">
          <p>{t("details.failed")}</p>
          <button
            type="button"
            onClick={() =>
              void (isFetchNextPageError ? fetchNextPage() : query.refetch())
            }
          >
            {t("list.reload")}
          </button>
        </div>
      ) : null}
      <div ref={end} />
    </div>
  );
}

/** A message has an address once. */
const rowKey = (row: SharedAttachment | SharedLink) =>
  "url" in row ? `${row.message_id} ${row.url}` : row.id;

function Media({ channelId, fold, onJump }: ListProps) {
  const t = useT(chat);
  const openViewer = useContext(OpenViewer);
  const { isCovered, onReveal } = useCovers();
  return (
    <SharedList channelId={channelId} kind="media" fold={fold}>
      {(file, files) => (
        <>
          <div className="lr-shared-cover" tabIndex={-1}>
            {isCovered(file) ? (
              <SpoilerCover
                className="lr-shared-open"
                onReveal={() => onReveal([file])}
              >
                <Face file={file} />
              </SpoilerCover>
            ) : (
              <MediaTile
                file={file}
                onOpen={() => {
                  // ← and → step through the pictures of its message.
                  const gallery = files.filter(
                    (other) =>
                      other.message_id === file.message_id &&
                      !isVideoType(other.content_type) &&
                      !isCovered(other),
                  );
                  openViewer({
                    image: lightboxImage(file),
                    gallery: isVideoType(file.content_type)
                      ? undefined
                      : gallery.map(lightboxImage),
                    from: {
                      id: file.message_id,
                      author: file.author,
                      created_at: file.created_at,
                    },
                  });
                }}
              />
            )}
          </div>
          <div className="lr-shared-about">
            <Sent row={file} />
            <IconButton
              size="xs"
              label={t("lightbox.jump")}
              icon={<ChatIcon size={15} />}
              onClick={() => onJump(file.message_id)}
            />
          </div>
        </>
      )}
    </SharedList>
  );
}

function MediaTile({
  file,
  onOpen,
}: {
  file: SharedAttachment;
  onOpen: () => void;
}) {
  const t = useT(chat);
  const { link } = useDownload();
  const video = isVideoType(file.content_type);
  if (video && !playable("video", file.content_type))
    return (
      <a
        className="lr-shared-open"
        href={attachmentDownloadUrl(file.id)}
        download={file.filename}
        {...link}
      >
        <Face file={file} />
      </a>
    );
  return (
    <button
      type="button"
      className="lr-shared-open"
      aria-label={t(video ? "details.open" : "attachment.enlargeLabel", {
        name: file.description ?? file.filename,
      })}
      onClick={onOpen}
    >
      <Face file={file} />
    </button>
  );
}

/** The picture, a video's first one, or the name of what shows none. */
function Face({ file }: { file: SharedAttachment }) {
  const [failed, setFailed] = useState(false);
  const video = isVideoType(file.content_type);
  if (failed || (video && !playable("video", file.content_type)))
    return (
      <span className="lr-shared-name">
        <FileIcon size={20} />
        <span>{file.filename}</span>
      </span>
    );
  if (!video)
    return (
      <img
        src={
          file.thumbnail ? thumbnailUrl(file.id, 400) : attachmentUrl(file.id)
        }
        alt=""
        loading="lazy"
        onError={() => setFailed(true)}
      />
    );
  return (
    <>
      <video
        src={attachmentUrl(file.id)}
        preload="metadata"
        muted
        playsInline
        tabIndex={-1}
        onError={() => setFailed(true)}
      />
      <span className="lr-shared-play" aria-hidden="true">
        <PlayIcon size={18} />
      </span>
    </>
  );
}

function Files({ channelId, fold, onJump }: ListProps) {
  const covers = useCovers();
  return (
    <SharedList channelId={channelId} kind="files" fold={fold}>
      {(file) => (
        <Row row={file} onJump={onJump}>
          <OtherFiles files={[file]} small {...covers} />
        </Row>
      )}
    </SharedList>
  );
}

function Links({ channelId, fold, onJump }: ListProps) {
  const spoilersShown = useSpoilersShown();
  const [revealed, setRevealed] = useState<readonly string[]>([]);
  return (
    <SharedList channelId={channelId} kind="links" fold={fold}>
      {(link) => (
        <Row row={link} onJump={onJump}>
          <div className="lr-spoiler-file" tabIndex={-1}>
            {link.spoiler &&
            !spoilersShown &&
            !revealed.includes(rowKey(link)) ? (
              <SpoilerCover
                onReveal={() => setRevealed((keys) => [...keys, rowKey(link)])}
              />
            ) : (
              <a
                className="lr-shared-link"
                href={link.url}
                target="_blank"
                rel="noopener noreferrer nofollow"
                onClick={confirmLeaving}
              >
                {link.title ? <strong>{link.title}</strong> : null}
                <span>{link.url}</span>
              </a>
            )}
          </div>
        </Row>
      )}
    </SharedList>
  );
}

function Row({
  row,
  onJump,
  children,
}: {
  row: SharedAttachment | SharedLink;
  onJump: (id: string) => void;
  children: ReactNode;
}) {
  const t = useT(chat);
  return (
    <>
      <div className="lr-shared-main">
        {children}
        <Sent row={row} />
      </div>
      <Button
        size="sm"
        variant="secondary"
        onClick={() => onJump(row.message_id)}
      >
        {t("pane.jump")}
      </Button>
    </>
  );
}

function Sent({ row }: { row: SharedAttachment | SharedLink }) {
  return (
    <p className="lr-shared-sent">
      <strong>
        {personName(row.author)}
        <BotLabel of={row.author} />
      </strong>
      <time dateTime={row.created_at} title={formatFull(row.created_at)}>
        {formatWhen(row.created_at)}
      </time>
    </p>
  );
}
