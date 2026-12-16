// The document around every public page: <html lang>, and a <head> with
// the title, description, stylesheet, optional module script (landing only),
// icon and the links between the languages. The head is written as text:
// React 19 moves <link> and <meta> to the top of <head>, which would take
// them out of the APP_PUBLIC_URL block they must stay in.

import type { ReactNode } from "react";

import type { Locale } from "../i18n/locale.ts";
import { escapeHtml, KEY, value } from "./keys.ts";
import { textsIn } from "./text.ts";

export type FrameProps = {
  locale: Locale;
  title: string;
  description: string;
  stylesheet: string;
  /** Optional hashed module script for the landing page's parallax stage. */
  script?: string;
  /** Body class name to scope page layout cleanly. */
  bodyClass?: string;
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
  stylesheet,
  script,
  paths,
  defaultPath,
  image,
  noindex,
}: Omit<FrameProps, "children" | "bodyClass">): string {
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
    tag("meta", {
      name: "theme-color",
      content: "#131522",
      media: "(prefers-color-scheme: dark)",
    }),
    tag("meta", {
      name: "theme-color",
      content: "#e1e2e7",
      media: "(prefers-color-scheme: light)",
    }),
    `<title>${escapeHtml(title)}</title>`,
    tag("meta", { name: "description", content: description }),
    ...(noindex ? [tag("meta", { name: "robots", content: "noindex" })] : []),
    tag("link", {
      rel: "icon",
      type: "image/png",
      href: "/icons/icon-192.png",
    }),
    tag("link", { rel: "stylesheet", href: stylesheet }),
    ...(script
      ? [`<script type="module" src="${escapeHtml(script)}"></script>`]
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

export function PublicFrame({ children, bodyClass, ...props }: FrameProps) {
  return (
    <html lang={props.locale}>
      <head dangerouslySetInnerHTML={{ __html: `\n${head(props)}\n` }} />
      <body className={bodyClass}>{children}</body>
    </html>
  );
}

/** Crisp geometric twin-bubble mark that adapts automatically to light & dark. */
export function Brand({ href = "/" }: { href?: string }) {
  return (
    <a className="public-brand" href={href}>
      <svg
        className="public-brand__mark"
        width={28}
        height={28}
        viewBox="0 0 28 28"
        aria-hidden="true"
        focusable="false"
      >
        <rect
          x="2"
          y="3"
          width="16"
          height="13"
          rx="4"
          className="public-brand__back"
        />
        <path d="M6 15.5L5.5 20L10.5 16H6Z" className="public-brand__back" />
        <rect
          x="10"
          y="10"
          width="16"
          height="13"
          rx="4"
          className="public-brand__front"
        />
        <path d="M22 22.5L22.5 26.5L17.5 23H22Z" className="public-brand__front" />
      </svg>
      <span>{/* i18n-ok */}Gelabber</span>
    </a>
  );
}

/**
 * Pure-CSS light/system/dark segmented toggle for script-free subpages
 * (Legal & Feedback). Styled via `:root:has(#site-theme-light:checked)` in
 * public.css so visitors can switch appearance without any JavaScript.
 */
export function StaticThemeSwitch({ locale }: { locale: Locale }) {
  const text = textsIn(locale);
  return (
    <fieldset className="theme-switch">
      <legend className="sr-only">{text("theme.label")}</legend>
      <label className="theme-switch__opt">
        <input
          type="radio"
          name="site-theme"
          id="site-theme-light"
          value="light"
        />
        <span>{text("theme.light")}</span>
      </label>
      <label className="theme-switch__opt">
        <input
          type="radio"
          name="site-theme"
          id="site-theme-system"
          value="system"
          defaultChecked
        />
        <span>{text("theme.system")}</span>
      </label>
      <label className="theme-switch__opt">
        <input
          type="radio"
          name="site-theme"
          id="site-theme-dark"
          value="dark"
        />
        <span>{text("theme.dark")}</span>
      </label>
    </fieldset>
  );
}
