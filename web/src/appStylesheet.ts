// A stylesheet link in the page's head holds back every paint, so the splash
// would wait for the app's whole CSS. The build turns that link into a preload
// (vite.config.ts); the entry adds the stylesheet itself and renders only once
// it has loaded, so the app is never drawn without it.

/** Build step: the shell's one stylesheet link, as a preload. Other pages that
 * a check builds with this config have no entry that adds it again. */
export function preloadStylesheet(
  html: string,
  { path }: { path: string },
): string {
  if (path !== "/index.html") return html;
  const links = html.match(/<link rel="stylesheet"/g) ?? [];
  if (links.length !== 1)
    throw new Error(
      `index.html: expected 1 stylesheet link, found ${links.length}`,
    );
  return html.replace(links[0], '<link rel="preload" as="style"');
}

/** Adds the preloaded stylesheet. Resolves when it applies, never when it
 * fails: the splash then says that the app could not be loaded. */
export function applyStylesheet(): Promise<void> {
  const preload = document.querySelector<HTMLLinkElement>(
    'link[rel="preload"][as="style"]',
  );
  // The dev server puts the styles in by itself.
  if (!preload) return Promise.resolve();
  return new Promise((resolve) => {
    const link = document.createElement("link");
    link.rel = "stylesheet";
    link.crossOrigin = preload.crossOrigin;
    link.href = preload.href;
    link.onload = () => resolve();
    link.onerror = () =>
      document.querySelector(".boot-splash")?.setAttribute("data-failed", "");
    // Not at the end of the body: the styles of lazy chunks go to the end of
    // the head and have to stay behind these. The preload stays, or WebKit
    // drops one that is still loading and asks a second time.
    preload.after(link);
  });
}
