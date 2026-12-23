import {
  Fragment,
  useCallback,
  useEffect,
  useMemo,
  useState,
  type CSSProperties,
  type MouseEvent,
  type ReactNode,
} from "react";

import { ChannelMention } from "../components/ChannelMention.tsx";
import { TimeMention } from "../components/TimeMention.tsx";
import { CopyLabel } from "../components/ui/CopyButton.tsx";
import { COPIED_MS, useCopied } from "../components/ui/useCopied.ts";
import { translate, useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { common } from "../i18n/catalogs/common.ts";
import { useCurrentLocale } from "../i18n/locale.ts";
import { useServerEmoji } from "../components/serverEmojiContext.ts";
import type { ServerEmoji } from "../servers/types.ts";
import { fingerTap } from "../components/fingerTap.ts";
import { isPlainClick } from "../components/plainClick.ts";
import { notify, notifyError } from "../components/toasts.ts";
import { copyText } from "../servers/clipboard.ts";
import { ownOrigin, parseAppLink } from "./appLinks.ts";
import { useOpenInApp } from "./useOpenInApp.ts";
import { CodeText } from "./CodeText.tsx";
import { codeTokens } from "./codeTokens.ts";
import { emojiRuns, isJumbo } from "./emojiText.ts";
import { confirmLeaving } from "./externalLinks.tsx";
import { loadEmojiTitles, noTitle, useEmojiTitles } from "./emojiTitles.ts";
import { isMasked, realAddress } from "./linkText.ts";
import {
  parseMessage,
  parseProfileText,
  type Block,
  type Inline,
  type ListItem,
} from "./markdown.ts";
import { markMatches } from "./searchTerms.ts";
import { useSpoilersShown } from "./spoilers.ts";

export type MentionPart =
  | { type: "mention"; userId: string }
  | { type: "role"; roleId: string }
  | { type: "everyone" | "here" };
/** Draws a mention; without one, the raw token is shown. `interactive` is
 * false where the text sits inside a button (search hits). */
export type MentionRenderer = (
  part: MentionPart,
  interactive: boolean,
) => ReactNode;

/**
 * A message's text with its markdown (#250). `interactive={false}` is for
 * places that are themselves a button, like search hits: links and the copy
 * button turn into plain text there and spoilers open on no click. `highlight`
 * marks these words (lower-cased) in the text outside
 * spoilers, code and links. Interactive content draws a message of only
 * emoji large and names each emoji in its text on hover (GEL-177). A
 * server's own emoji is a picture where the server around it has it
 * (`useServerEmoji`), else `:name:`. `reading="profile"` reads an "About
 * me" (GEL-87): inline formatting and links only, never large emoji.
 */
export function MessageContent({
  content,
  renderMention,
  interactive = true,
  highlight = NO_TERMS,
  reading = "message",
}: {
  content: string;
  renderMention?: MentionRenderer;
  interactive?: boolean;
  highlight?: readonly string[];
  reading?: "message" | "profile";
}) {
  const blocks = useMemo(
    () => (reading === "profile" ? parseProfileText : parseMessage)(content),
    [reading, content],
  );
  const serverEmoji = useServerEmoji();
  const own = useMemo(
    () => new Map(serverEmoji.map((emoji) => [emoji.id, emoji])),
    [serverEmoji],
  );
  const jumbo = useMemo(
    () =>
      interactive &&
      reading === "message" &&
      isJumbo(blocks, (id) => own.has(id)),
    [interactive, reading, blocks, own],
  );
  const locale = useCurrentLocale();
  const emojiTitle = useEmojiTitles();
  const loadTitles = useCallback(() => void loadEmojiTitles(locale), [locale]);
  const openInApp = useOpenInApp();
  // The same elements while nothing changed: a list re-renders its rows on
  // every new message, and React then skips this text instead of building
  // it again, with a span for each emoji (GEL-522).
  const nodes = useMemo(() => {
    const ctx = {
      renderMention,
      interactive,
      highlight,
      jumbo,
      own,
      hidden: false,
      emojiTitle,
      loadTitles,
      origin: ownOrigin(),
      openInApp,
    };
    return blocks.map((block, n) => renderBlock(block, n, ctx));
  }, [
    blocks,
    renderMention,
    interactive,
    highlight,
    jumbo,
    own,
    emojiTitle,
    loadTitles,
    openInApp,
  ]);
  return <>{nodes}</>;
}

const NO_TERMS: readonly string[] = [];

type Ctx = {
  renderMention?: MentionRenderer;
  interactive: boolean;
  highlight: readonly string[];
  /** A message of only emoji: its paragraph is drawn large. */
  jumbo: boolean;
  /** The server's own emoji, by id. */
  own: ReadonlyMap<string, ServerEmoji>;
  /** Inside a spoiler not yet revealed. */
  hidden: boolean;
  /** An emoji's name on hover; `noTitle` inside a hidden spoiler. */
  emojiTitle: (emoji: string) => string | undefined;
  /** Loads the names, on the first hover over an emoji. */
  loadTitles: () => void;
  /** This app's origin: links to its pages open in place. */
  origin: string | null;
  /** Goes to a page of the app; false where there is no router. */
  openInApp: (path: string) => boolean;
};

/** Plain text, with the searched words in `<mark>` and, in interactive
 * content, each emoji in a span that names it on hover. */
function marked(text: string, key: number, ctx: Ctx) {
  if (!ctx.highlight.length) return withEmoji(text, key, ctx);
  return (
    <Fragment key={key}>
      {markMatches(text, ctx.highlight).map((run, n) =>
        run.match ? (
          <mark key={n} className="lr-search-mark">
            {withEmoji(run.text, n, ctx)}
          </mark>
        ) : (
          withEmoji(run.text, n, ctx)
        ),
      )}
    </Fragment>
  );
}

/** Each emoji a plain span, not a component: a message can hold thousands
 * of them, and a hook per emoji made such messages slow to draw (GEL-522). */
function withEmoji(text: string, key: number, ctx: Ctx): ReactNode {
  if (!ctx.interactive) return text;
  const runs = emojiRuns(text);
  if (!runs.some((run) => run.emoji)) return text;
  return (
    <Fragment key={key}>
      {runs.map((run, n) =>
        run.emoji ? (
          <span
            key={n}
            className="lr-emoji"
            title={ctx.emojiTitle(run.text)}
            onPointerEnter={ctx.loadTitles}
          >
            {run.text}
          </span>
        ) : (
          run.text
        ),
      )}
    </Fragment>
  );
}

function renderBlock(block: Block, key: number, ctx: Ctx): ReactNode {
  switch (block.type) {
    case "paragraph":
      return (
        <span key={key} className={ctx.jumbo ? "lr-md-jumbo" : undefined}>
          {renderInline(block.children, ctx)}
        </span>
      );
    case "quote":
      return ctx.interactive ? (
        <blockquote key={key} className="lr-md-quote">
          {renderInline(block.children, ctx)}
        </blockquote>
      ) : (
        <span key={key} className="lr-md-quote">
          {renderInline(block.children, ctx)}
        </span>
      );
    case "heading": {
      const className = `lr-md-heading lr-md-h${block.level}`;
      const children = renderInline(block.children, ctx);
      // Below the page's own headings.
      const Tag = ctx.interactive ? (`h${block.level + 2}` as "h3") : "span";
      return (
        <Tag key={key} className={className}>
          {children}
        </Tag>
      );
    }
    case "subtext":
      return (
        <span key={key} className="lr-md-subtext">
          {renderInline(block.children, ctx)}
        </span>
      );
    case "list":
      return renderList(block.start, block.items, key, ctx);
    case "spoiler":
      return (
        <Spoiler
          key={key}
          block
          ctx={ctx}
          render={(inside) =>
            block.blocks.map((inner, n) => renderBlock(inner, n, inside))
          }
        />
      );
    case "codeblock":
      return (
        <CodeBlock
          key={key}
          lang={block.lang}
          text={block.text}
          interactive={ctx.interactive}
        />
      );
  }
}

/** Lists outside interactive content are spans: a button holds no `<ul>`. */
function renderList(
  start: number | null,
  items: ListItem[],
  key: number,
  ctx: Ctx,
): ReactNode {
  const Tag = !ctx.interactive ? "span" : start === null ? "ul" : "ol";
  const Item = ctx.interactive ? "li" : "span";
  const digits = String((start ?? 0) + items.length - 1).length;
  return (
    <Tag
      key={key}
      className={`lr-md-list${start === null ? "" : " lr-md-numbers"}`}
      {...(Tag === "ol" && { start: start ?? undefined })}
      style={
        digits > 2
          ? ({ "--lr-md-more-digits": digits - 2 } as CSSProperties)
          : undefined
      }
    >
      {items.map((item, n) => (
        <Item
          key={n}
          className="lr-md-item"
          style={
            Item === "span" && start !== null
              ? { counterReset: `list-item ${start + n - 1}` }
              : undefined
          }
        >
          {renderInline(item.children, ctx)}
          {item.lists.map((list, m) =>
            renderList(
              list.start,
              list.items.map((children) => ({ children, lists: [] })),
              m,
              ctx,
            ),
          )}
        </Item>
      ))}
    </Tag>
  );
}

function renderInline(nodes: Inline[], ctx: Ctx): ReactNode[] {
  return nodes.map((node, key) => {
    switch (node.type) {
      case "text":
        return marked(node.text, key, ctx);
      case "strong":
        return <strong key={key}>{renderInline(node.children, ctx)}</strong>;
      case "em":
        return <em key={key}>{renderInline(node.children, ctx)}</em>;
      case "underline":
        return (
          <span key={key} className="lr-md-underline">
            {renderInline(node.children, ctx)}
          </span>
        );
      case "strike":
        return <s key={key}>{renderInline(node.children, ctx)}</s>;
      case "spoiler":
        return (
          <Spoiler
            key={key}
            ctx={ctx}
            render={(inside) => renderInline(node.children, inside)}
          />
        );
      case "code":
        return (
          <code
            key={key}
            className="lr-md-code"
            data-tap={ctx.interactive || undefined}
            {...(ctx.interactive && fingerTap(copyCode))}
          >
            {node.text}
          </code>
        );
      case "link":
        return (
          <Fragment key={key}>
            {ctx.interactive ? (
              <a
                href={node.href}
                {...linkTarget(node.href, ctx)}
                className="lr-md-link"
                title={isMasked(node) ? node.href : undefined}
              >
                {node.text}
              </a>
            ) : (
              <span className="lr-md-link">{node.text}</span>
            )}
            {withAddress(realAddress(node))}
          </Fragment>
        );
      case "mention":
      case "role":
      case "everyone":
      case "here":
        return (
          <span key={key}>
            {ctx.renderMention?.(node, ctx.interactive) ?? rawMention(node)}
          </span>
        );
      case "channel":
        return (
          <ChannelMention
            key={key}
            channelId={node.channelId}
            interactive={ctx.interactive}
            openInApp={ctx.openInApp}
          />
        );
      case "emoji": {
        const emoji = ctx.own.get(node.id);
        if (!emoji) return marked(`:${node.name}:`, key, ctx);
        const name = `:${emoji.name}:`;
        return (
          <img
            key={key}
            src={emoji.url}
            alt={name}
            title={ctx.hidden ? undefined : name}
            draggable={false}
            className="lr-server-emoji"
          />
        );
      }
      case "time":
        return (
          <TimeMention
            key={key}
            at={node.at}
            style={node.style}
            interactive={ctx.interactive}
          />
        );
    }
  });
}

/** Inline code has no button to copy it, as a code block does. In a dialog
 * its text can be selected, and the toast would lie under it. */
async function copyCode(code: HTMLElement) {
  if (code.closest("dialog")) return;
  if (await copyText(code.textContent)) notify(translate(common, "copied"));
  else notifyError(new Error(translate(chat, "content.copyFailed")));
}

/** Where a link whose text names another address really goes. */
function withAddress(address: string | null): ReactNode {
  return address && <span className="lr-md-address">{` (${address})`}</span>;
}

function rawMention(part: MentionPart): string {
  switch (part.type) {
    case "mention":
      return `<@${part.userId}>`;
    case "role":
      return `<@&${part.roleId}>`;
    default:
      return `@${part.type}`;
  }
}

/** Web links open in a new tab, after asking when they lead to another
 * site (GEL-161). A mail link would leave an empty one, and a page of this
 * app opens in place on a plain click (GEL-310); a middle or Ctrl click
 * still gives it a tab of its own. */
function linkTarget(href: string, ctx: Ctx) {
  const inApp = ctx.origin ? parseAppLink(href, ctx.origin) : null;
  if (inApp)
    return {
      onClick: (event: MouseEvent<HTMLAnchorElement>) => {
        if (isPlainClick(event) && ctx.openInApp(inApp.path))
          event.preventDefault();
      },
    };
  if (/^https?:/i.test(href))
    return {
      target: "_blank",
      rel: "noopener noreferrer nofollow",
      onClick: confirmLeaving,
    };
  return {};
}

function Spoiler({
  block = false,
  ctx,
  render,
}: {
  /** It holds whole blocks: one around a code block. */
  block?: boolean;
  ctx: Ctx;
  /** The content, drawn with the context inside the spoiler. */
  render: (inside: Ctx) => ReactNode;
}) {
  const t = useT(chat);
  const [clicked, setClicked] = useState(false);
  const shown = useSpoilersShown() || clicked;
  const content = render({
    ...ctx,
    highlight: NO_TERMS,
    hidden: !shown,
    // Emoji stay unnamed until the spoiler is revealed.
    emojiTitle: shown ? ctx.emojiTitle : noTitle,
  });
  const className = [
    "lr-md-spoiler",
    block ? "is-block" : "",
    shown ? "lr-md-spoiler-shown" : "",
  ]
    .filter(Boolean)
    .join(" ");
  if (!ctx.interactive) return <span className={className}>{content}</span>;
  const Tag = block ? "div" : "span";
  // One element before and after revealing: it keeps the keyboard focus
  // (tabIndex -1) instead of dropping it to the page.
  return (
    <Tag
      className={className}
      role={shown ? undefined : "button"}
      tabIndex={shown ? -1 : 0}
      aria-label={shown ? undefined : t("content.showSpoilerLabel")}
      onClick={(event) => {
        if (shown) return;
        event.stopPropagation();
        setClicked(true);
      }}
      onKeyDown={(event) => {
        if (!shown && (event.key === "Enter" || event.key === " ")) {
          event.preventDefault();
          setClicked(true);
        }
      }}
    >
      {shown ? (
        content
      ) : (
        // Links inside stay out of reach, by keyboard too, until revealed.
        <Tag aria-hidden inert>
          {content}
        </Tag>
      )}
    </Tag>
  );
}

function CodeBlock({
  lang,
  text,
  interactive,
}: {
  lang: string | null;
  text: string;
  interactive: boolean;
}) {
  const t = useT(chat);
  const tc = useT(common);
  const { copied, flash } = useCopied();
  const [failed, setFailed] = useState(false);
  // Plain spans, built again only when the code changes, as the rest of the
  // message's text is.
  const code = useMemo(
    () => <CodeText tokens={codeTokens(lang, text)} />,
    [lang, text],
  );
  useEffect(() => {
    if (!failed) return;
    const timer = window.setTimeout(() => setFailed(false), COPIED_MS);
    return () => window.clearTimeout(timer);
  }, [failed]);
  if (!interactive)
    return (
      <span className="lr-md-codeblock">
        <code>{code}</code>
      </span>
    );
  return (
    <div className="lr-md-codeblock">
      <div className="lr-md-codeblock-bar">
        <span>{lang ?? ""}</span>
        <button
          type="button"
          onClick={() =>
            // The clipboard is missing outside a secure context and in
            // some web views.
            void copyText(text).then((done) => {
              setFailed(!done);
              if (done) flash();
            })
          }
        >
          {failed ? (
            t("content.copyFailed")
          ) : (
            <CopyLabel copied={copied} iconSize={13}>
              {tc("copy")}
            </CopyLabel>
          )}
        </button>
      </div>
      <pre>
        <code data-lang={lang ?? undefined}>{code}</code>
      </pre>
    </div>
  );
}
