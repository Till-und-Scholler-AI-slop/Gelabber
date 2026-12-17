// The document around every public page: <html lang>, and a <head> with
// the title, description, stylesheets, icon, the links between the
// languages and, on the landing page only, its two same-origin scripts
// (render.tsx decides which page gets what). The head is written as
// text: React 19 moves <link> and <meta> to the top of <head>, which would
// take them out of the APP_PUBLIC_URL block they must stay in.

import type { ReactNode } from "react";

import type { Locale } from "../i18n/locale.ts";
import defaults from "../theme/defaults.json";
import { escapeHtml, KEY, value } from "./keys.ts";

/** The built files a page loads: its stylesheets in order, at most one
 * script that runs before the page is painted, and one module script. */
export type PageAssets = {
  stylesheets: readonly string[];
  blockingScript?: string;
  script?: string;
};

export type FrameProps = {
  locale: Locale;
  title: string;
  description: string;
  assets: PageAssets;
  /** This page's path in each language. */
  paths: Record<Locale, string>;
  /** The path search engines get for any other language, if any. */
  defaultPath?: string;
  /** A picture for link previews, as a path. */
  image?: string;
  /** Keeps search engines from listing the page (the feedback pages). */
  noindex?: boolean;
  children: ReactNode;
};

const OG_LOCALE: Record<Locale, string> = { de: "de_DE", en: "en_GB" };

function head({
  locale,
  title,
  description,
  assets,
  paths,
  defaultPath,
  image,
  noindex,
}: Omit<FrameProps, "children">): string {
  const origin = value(KEY.publicUrl);
  const tag = (name: string, attributes: Record<string, string>) =>
    `<${name}${Object.entries(attributes)
      .map(([key, text]) => ` ${key}="${escapeHtml(text)}"`)
      .join("")}>`;
  const alternates = (["de", "en"] as const).map((lang) =>
    tag("link", {
      rel: "alternate",
      hreflang: lang,
      href: origin + paths[lang],
    }),
  );
  if (defaultPath)
    alternates.push(
      tag("link", {
        rel: "alternate",
        hreflang: "x-default",
        href: origin + defaultPath,
      }),
    );
  return [
    '<meta charset="utf-8">',
    tag("meta", {
      name: "viewport",
      content: "width=device-width, initial-scale=1",
    }),
    tag("meta", { name: "color-scheme", content: "dark light" }),
    ...(["dark", "light"] as const).map((scheme) =>
      tag("meta", {
        name: "theme-color",
        content: defaults[scheme].background,
        media: `(prefers-color-scheme: ${scheme})`,
      }),
    ),
    `<title>${escapeHtml(title)}</title>`,
    tag("meta", { name: "description", content: description }),
    ...(noindex ? [tag("meta", { name: "robots", content: "noindex" })] : []),
    tag("link", {
      rel: "icon",
      type: "image/png",
      href: "/icons/icon-192.png",
    }),
    ...assets.stylesheets.map((href) =>
      tag("link", { rel: "stylesheet", href }),
    ),
    ...(assets.blockingScript
      ? [`${tag("script", { src: assets.blockingScript })}</script>`]
      : []),
    ...(assets.script
      ? [`${tag("script", { type: "module", src: assets.script })}</script>`]
      : []),
    tag("meta", { property: "og:type", content: "website" }),
    tag("meta", { property: "og:site_name", content: "Gelabber" }),
    tag("meta", { property: "og:title", content: title }),
    tag("meta", { property: "og:description", content: description }),
    tag("meta", { property: "og:locale", content: OG_LOCALE[locale] }),
    `<!--if:${KEY.publicUrl}-->`,
    tag("link", { rel: "canonical", href: origin + paths[locale] }),
    ...alternates,
    tag("meta", { property: "og:url", content: origin + paths[locale] }),
    ...(image
      ? [tag("meta", { property: "og:image", content: origin + image })]
      : []),
    `<!--end:${KEY.publicUrl}-->`,
  ].join("\n");
}

export function PublicFrame({ children, ...props }: FrameProps) {
  return (
    <html lang={props.locale}>
      <head dangerouslySetInnerHTML={{ __html: `\n${head(props)}\n` }} />
      <body>{children}</body>
    </html>
  );
}

/** The app icon's bubbles and the name, linking to `/`. The front bubble has
 * the text's colour, so it shows on a light page too. */
export function Brand() {
  return (
    <a className="public-brand" href="/">
      <svg width={32} height={32} viewBox="0 0 84 84" aria-hidden="true">
        <path
          fill="#e89b5a"
          d="M25 17.5h22a11 11 0 0 1 11 11V35H43.500a15 15 0 0 0-14.500 15v5l-8-8.500A13.500 13.500 0 0 1 14 34v-5.500a11 11 0 0 1 11-11Z"
        />
        <path
          fill="currentColor"
          d="M43.500 37.500H60a11 11 0 0 1 11 11V54a11 11 0 0 1-7.500 10.400L59.500 73l-5-8h-11A11.500 11.500 0 0 1 32 53.500V49a11.500 11.500 0 0 1 11.500-11.500Z"
        />
      </svg>
      {/* i18n-ok */}Gelabber
    </a>
  );
}
