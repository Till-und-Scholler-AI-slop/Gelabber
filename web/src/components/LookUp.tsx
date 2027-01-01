// Looking something up in a conversation, beside it: the search, what was
// shared (GEL-148) and the pin list of GEL-116.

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
import { common } from "../i18n/catalogs/common.ts";
import {
  MessageSearch,
  type Elsewhere,
  type WideSearch,
} from "../messages/MessageSearch.tsx";
import type { SearchOrder } from "../messages/search.ts";
import { SearchChoices } from "../messages/SearchChoices.tsx";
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
import { nextChipIndex } from "./ui/chipKeys.ts";
import { IconButton } from "./ui/IconButton.tsx";
import { SkeletonRows } from "./ui/Skeleton.tsx";
import type { LookUpTab } from "./memberPanelState.ts";
import { SearchField } from "./SearchField.tsx";
import type { usePaneSearch } from "./usePaneSearch.ts";
import "./lookUp.css";

const TABS = ["all", "pins", "media", "files", "links"] as const;

/** The search a look-up holds: its field and where it looks. */
type Searching = ReturnType<typeof usePaneSearch>;

type LookUpProps = {
  search: Searching;
  /** Names what the field searches. */
  searchLabel: string;
  wide: WideSearch | undefined;
  elsewhere?: Elsewhere;
  /** It stands beside the chat; else in its place, with a way back. */
  beside: boolean;
  onClose: () => void;
  channelId: string;
  fold: boolean;
  onJump: (id: string) => void;
};

/** Everything a conversation holds, looked up beside it: one field to
 * search, then the pins, pictures, files and links. */
export function LookUp({
  about,
  tab,
  onTab,
  pins,
  ...frame
}: LookUpProps & {
  /** What the conversation is about, over the lists. */
  about?: ReactNode;
  tab: LookUpTab;
  onTab: (tab: LookUpTab) => void;
  pins: PinListProps;
}) {
  const t = useT(chat);
  const id = useId();
  const { channelId, fold, onJump, search } = frame;
  const list = { channelId, fold, onJump };
  const { searching, setText } = search;
  const shown = searching ? "all" : tab;
  const choose = (next: LookUpTab) => {
    setText("");
    onTab(next);
  };
  return (
    <LookUpFrame
      {...frame}
      tabs={
        <div
          role="tablist"
          aria-label={t("details.title")}
          className="lr-details-tabs"
        >
          {TABS.map((name, index) => (
            <button
              key={name}
              type="button"
              role="tab"
              id={`${id}-${name}`}
              aria-controls={`${id}-panel`}
              aria-selected={name === shown}
              tabIndex={name === shown ? 0 : -1}
              className="lr-details-tab"
              onClick={() => choose(name)}
              onKeyDown={(event) => {
                const next = nextChipIndex(
                  event.key,
                  index,
                  TABS.map(() => false),
                );
                if (next === null) return;
                event.preventDefault();
                choose(TABS[next]!);
                const sibling =
                  event.currentTarget.parentElement?.children[next];
                if (sibling instanceof HTMLElement) sibling.focus();
              }}
            >
              {t(`details.${name}`)}
            </button>
          ))}
        </div>
      }
    >
      <div
        role="tabpanel"
        id={`${id}-panel`}
        aria-labelledby={`${id}-${tab}`}
        className="lr-details-panel"
      >
        {tab === "all" ? (
          <Overview about={about} list={list} pins={pins} onTab={onTab} />
        ) : null}
        {tab === "media" ? <Media {...list} /> : null}
        {tab === "files" ? <Files {...list} /> : null}
        {tab === "links" ? <Links {...list} /> : null}
        {tab === "pins" ? <PinList {...pins} /> : null}
      </div>
    </LookUpFrame>
  );
}

/** The field, the choices of a search under it, and its hits in place of
 * `children`. */
export function LookUpFrame({
  search,
  searchLabel,
  wide,
  elsewhere,
  beside,
  onClose,
  channelId,
  forum = false,
  fold,
  onJump,
  tabs,
  children,
}: LookUpProps & {
  /** It is a forum: the hits are in its posts. */
  forum?: boolean;
  tabs?: ReactNode;
  children?: ReactNode;
}) {
  const t = useT(chat);
  const tc = useT(common);
  const [order, setOrder] = useState<SearchOrder>("newest");
  // Once the field was used, its choices stay under it.
  const [used, setUsed] = useState(false);
  return (
    <aside
      className="lr-look-up"
      data-beside={beside || undefined}
      aria-label={t("details.title")}
    >
      <div
        className="lr-look-up__head"
        onFocus={(event) => {
          if (event.target instanceof HTMLInputElement) setUsed(true);
        }}
      >
        {beside ? null : (
          <IconButton
            size="sm"
            label={tc("back")}
            icon={<BackIcon size={18} />}
            onClick={onClose}
          />
        )}
        <SearchField
          field={search.field}
          value={search.text}
          onChange={search.setText}
          onEnter={search.searchNow}
          people={search.people}
          onLeaveEmpty={search.onLeaveEmpty}
          label={searchLabel}
        />
      </div>
      {tabs}
      {used || search.text ? (
        <SearchChoices
          text={search.text}
          onText={search.write}
          people={search.people}
          wide={wide}
          searchesWide={search.searchesWide}
          onScope={search.onScope}
          order={order}
          onOrder={setOrder}
        />
      ) : null}
      {search.searching ? (
        <MessageSearch
          channelId={channelId}
          forum={forum}
          text={search.searched}
          onText={search.write}
          people={search.people}
          wide={wide}
          elsewhere={elsewhere ?? wide}
          searchesWide={search.searchesWide}
          onScope={search.onScope}
          order={order}
          fold={fold}
          onJump={onJump}
          onClose={onClose}
        />
      ) : (
        children
      )}
    </aside>
  );
}

/** A few of everything, each part with the way to all of it. */
function Overview({
  about,
  list,
  pins,
  onTab,
}: {
  about: ReactNode;
  list: ListProps;
  pins: PinListProps;
  onTab: (tab: LookUpTab) => void;
}) {
  const t = useT(chat);
  const media = useShared(list.channelId, "media");
  const files = useShared(list.channelId, "files");
  const links = useShared(list.channelId, "links");
  const shared = [
    { tab: "media", query: media, few: 6, List: Media },
    { tab: "files", query: files, few: 3, List: Files },
    { tab: "links", query: links, few: 3, List: Links },
  ] as const;
  const pinned = pins.query.data?.pins.length ?? 0;
  const counts = shared.map(
    ({ query }) =>
      query.data?.pages.reduce((sum, page) => sum + page.rows.length, 0) ?? 0,
  );
  const reading =
    pins.query.isPending || shared.some(({ query }) => query.isPending);
  const failed =
    pins.query.isError || shared.some(({ query }) => query.isError);
  const nothing = pinned === 0 && counts.every((count) => count === 0);
  return (
    <div className="lr-search-results" aria-busy={reading || undefined}>
      {about}
      {pinned > 0 ? (
        <Part tab="pins" more={pinned > 3} onTab={onTab}>
          <PinList {...pins} few={3} />
        </Part>
      ) : null}
      {shared.map(({ tab, query, few, List }, index) =>
        counts[index]! > 0 ? (
          <Part
            key={tab}
            tab={tab}
            more={counts[index]! > few || query.hasNextPage}
            onTab={onTab}
          >
            <List {...list} few={few} />
          </Part>
        ) : null,
      )}
      {reading ? <SkeletonRows count={3} /> : null}
      {failed ? (
        <div role="alert">
          <p>{t("details.failed")}</p>
          <button
            type="button"
            onClick={() => {
              void pins.query.refetch();
              for (const { query } of shared) void query.refetch();
            }}
          >
            {t("list.reload")}
          </button>
        </div>
      ) : null}
      {nothing && !reading && !failed && !about ? (
        <p>{t("details.empty")}</p>
      ) : null}
    </div>
  );
}

function Part({
  tab,
  more,
  onTab,
  children,
}: {
  tab: Exclude<LookUpTab, "all">;
  more: boolean;
  onTab: (tab: LookUpTab) => void;
  children: ReactNode;
}) {
  const t = useT(chat);
  const name = t(`details.${tab}`);
  return (
    <section className="lr-look-up__part" aria-label={name}>
      <header>
        <h3>{name}</h3>
        {more ? (
          <button
            type="button"
            aria-label={`${t("details.showAll")}: ${name}`}
            onClick={() => onTab(tab)}
          >
            {t("details.showAll")}
          </button>
        ) : null}
      </header>
      {children}
    </section>
  );
}

type ListProps = Pick<PinListProps, "channelId" | "fold" | "onJump" | "few">;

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
  few,
  children,
}: {
  channelId: string;
  kind: K;
  fold: boolean;
  few?: number;
  children: (row: SharedLists[K], rows: readonly SharedLists[K][]) => ReactNode;
}) {
  const t = useT(chat);
  // In the overview, which shows a few, the overview reads the lists.
  const query = useShared(channelId, kind, few === undefined);
  const pages = query.data?.pages;
  const rows = pages?.flatMap((page) => page.rows).slice(0, few) ?? [];
  const runs = useBlockedRuns(rows, fold);
  const [unfolded, setUnfolded] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
  const scroller = useRef<HTMLDivElement>(null);
  const end = useRef<HTMLDivElement>(null);
  const { fetchNextPage, isFetchNextPageError } = query;
  const readsOn =
    few === undefined &&
    query.hasNextPage &&
    !query.isFetching &&
    !isFetchNextPageError;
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
      className={few === undefined ? "lr-search-results" : undefined}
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
        <SkeletonRows count={3} />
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

function Media({ channelId, fold, onJump, few }: ListProps) {
  const t = useT(chat);
  const openViewer = useContext(OpenViewer);
  const { isCovered, onReveal } = useCovers();
  return (
    <SharedList channelId={channelId} kind="media" fold={fold} few={few}>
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

function Files({ channelId, fold, onJump, few }: ListProps) {
  const covers = useCovers();
  return (
    <SharedList channelId={channelId} kind="files" fold={fold} few={few}>
      {(file) => (
        <Row row={file} onJump={onJump}>
          <OtherFiles files={[file]} small {...covers} />
        </Row>
      )}
    </SharedList>
  );
}

function Links({ channelId, fold, onJump, few }: ListProps) {
  const spoilersShown = useSpoilersShown();
  const [revealed, setRevealed] = useState<readonly string[]>([]);
  return (
    <SharedList channelId={channelId} kind="links" fold={fold} few={few}>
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
      <IconButton
        size="xs"
        label={t("lightbox.jump")}
        icon={<ChatIcon size={15} />}
        onClick={() => onJump(row.message_id)}
      />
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
